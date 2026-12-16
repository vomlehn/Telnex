//! What is checked before a configuration is allowed to run.
//!
//! The reliability argument for the whole architecture is that a graph is
//! checkable, and this is the check. `tcs-verify` runs it on the ground and
//! tcspecial runs the same code again aboard, so a configuration that is
//! refused is refused in the same words at a desk and in flight.
//!
//! Every problem names the thing it is about, and all of them are reported
//! rather than the first: somebody fixing a configuration wants the list, not
//! one item of it at a time.

use std::collections::{BTreeMap, BTreeSet};

use super::{terminals, Destination, Graph, Node};
use crate::types::{EndpointConfig, NetworkProtocol};
use crate::verify::About;

/// How much a problem matters to somebody editing the configuration.
///
/// Two kinds, and the difference is whether the configuration says something
/// wrong or has not finished saying it:
///
/// * an **error** is a configuration that contradicts itself or the rules. Two
///   nodes of one name, a link to a node that is not there, a link carrying
///   one stream into the other, two devices claiming one socket. Reading it
///   again will not make it true.
/// * a **warning** is a configuration that is not finished. A node whose
///   attributes are not all in yet -- no `path` on a sensor, no `inputs` on a
///   mean -- and a node nothing is linked to. That is what a half-built graph
///   looks like, and it is the state an editor leaves one in between one edit
///   and the next.
///
/// This changes no rule. [`Graph::check`](super::Graph::check) hands back
/// every problem either way and the flight software refuses a configuration
/// with any of them: a sensor whose device nobody named cannot be opened, so
/// it is not a question of degree aboard. What the split is for is the person:
/// a graph halfway through being drawn should not bury the mistakes in it under
/// the things they have not typed yet. `tcs-verify` says which is which and
/// exits nought where only warnings were found; tcs-cfge refuses to generate
/// code while any remain, warnings included, because code generated from an
/// unfinished configuration would not compile into anything that flies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// The configuration says something wrong.
    Error,
    /// The configuration has not finished saying it.
    Warning,
}

impl Severity {
    /// What this is called in a report.
    ///
    /// # Returns
    ///
    /// "error" or "warning".
    pub fn label(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

/// A terminal with nothing linked to it: see [`Graph::unlinked_terminals`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkedTerminal {
    /// The node, by its name.
    pub node: String,
    /// The terminal: `world-in`, `world-out`, `moc-in` or `moc-out`.
    pub terminal: &'static str,
    /// Whether the node means it to be left unlinked, marked so or always
    /// so: see [`terminals::is_optional`].
    pub optional: bool,
}

/// Something wrong with a configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Two nodes of one name. Links name nodes, so this makes a link
    /// ambiguous as well as a node.
    DuplicateNode { name: String },
    /// Two groups of one name.
    DuplicateGroup { name: String },
    /// A group nothing is in, which reads nothing on its interval.
    ///
    /// What a group whose name a node misspelled looks like from the group's
    /// end. tcs-cfge marked this as a fault long before anything aboard refused
    /// it, which made the editor and the flight software disagree about the one
    /// file.
    EmptyGroup { group: String },
    /// A node with no name, which nothing can link to.
    NamelessNode,
    /// A node whose type is no node type at all.
    ///
    /// An error and not a warning, which is what an attribute that is wrong
    /// is: a node whose attributes are unfinished is a node of a known kind
    /// that somebody is still describing, and one whose type is unknown is a
    /// node the flight software has no way to open -- most likely a misspelled
    /// type, which no amount of finishing will make work.
    UnknownType { node: String, node_type: String },
    /// A node of a device type the tcspecial it is for was built without.
    ///
    /// Not found by [`Graph::check`](super::Graph::check), which knows nothing
    /// of any build: asked of a graph with the types a build contains, by
    /// tcspecial as it loads and by tcs-verify's `--types`. See
    /// [`crate::graph::built`].
    NotBuilt {
        node: String,
        node_type: &'static str,
    },
    /// A link naming a node that is not in the configuration.
    ///
    /// `from` is the node the link leaves, which is where the link is written:
    /// a link is an attribute of that node, so a complaint about one belongs
    /// on its line.
    NoSuchNode {
        from: String,
        link: String,
        missing: String,
    },
    /// A link from a node to itself.
    SelfLink { node: String },
    /// A node in a group the configuration does not have.
    NoSuchGroup { node: String, group: String },
    /// A group whose interval cannot be read.
    BadInterval { group: String, why: String },
    /// A node that states a rate of its own while in a group.
    ///
    /// Two sensors in one group with rates of their own is a configuration
    /// whose own description disagrees with itself.
    IntervalInAGroup {
        node: String,
        group: String,
        attribute: &'static str,
    },
    /// A node that says how long to wait for an answer and asks nothing.
    ReadDelayWithoutTrigger { node: String },
    /// A device that sends of its own accord, is not asked, and states a
    /// rate anyway.
    ///
    /// Nothing in the vehicle decides when such a part's data exists -- a
    /// socket, a line, a bus of peers -- so a rate there would describe
    /// something nobody controls: its data is taken as it arrives. Which types
    /// send is `crate::graph::interface::node_sends`.
    RateOnASender { node: String, node_type: String },
    /// A node that has to be polled, in no group, that does not say how
    /// often.
    ///
    /// Nothing announces that such a node has something -- an I2C part, a
    /// device that answers a trigger, a wave -- so it is read on a timer, and
    /// the timer is the configuration's to set rather than tcspecial's to
    /// choose without saying.
    NoPollingInterval { node: String, why: Polled },
    /// Two links arriving at one input of one node.
    InputBoundTwice { node: String, input: String },
    /// A link end naming a terminal its node does not have, or naming one at
    /// the wrong end, or naming none where the node has several to choose
    /// between. See [`crate::graph::terminals`].
    BadTerminal {
        from: String,
        link: String,
        why: String,
    },
    /// A link whose two ends carry different streams: one of them is drawn
    /// backwards.
    CrossedStreams {
        from: String,
        link: String,
        leaves: String,
        arrives: String,
    },
    /// A device or a ground link with no link on it at all.
    NodeOnNoLink { node: String, node_type: String },
    /// One link written twice: the same data source to the same data sink.
    ///
    /// Two deliveries of every datum, and nothing in the drawing to show it:
    /// two lines between one pair of terminals lie on top of each other. The
    /// editor will not draw the second; a file may still say it.
    DuplicateLink { from: String, to: String },
    /// A command binding naming a node that is not there.
    NoSuchTarget { sets: String },
    /// A command binding that does not name an attribute.
    NoAttributeNamed { sets: String },
    /// A command binding naming an attribute longer than a SET_NODE carries:
    /// see [`crate::ATTRIBUTE_BYTES`].
    AttributeTooLong { sets: String },
    /// A command binding arriving on something that is not a gateway link.
    NotAGatewayLink { from: String },
    /// One command binding written twice: the same gateway node setting the
    /// same attribute.
    ///
    /// Refused rather than read as one, so that nothing about a binding
    /// depends on which of two copies of it is taken: the order bindings are
    /// written in means nothing.
    BindingTwice { from: String, sets: String },
    /// A log node whose attributes are not a log's.
    BadLog { node: String, why: String },
    /// A log node whose name is too long to name its files with: an error
    /// and not, as a log's attributes are, a warning, because a name is not
    /// a field somebody has yet to fill in. See
    /// [`crate::node::vehicle::log::name_fits`].
    LogNameTooLong { node: String, why: String },
    /// A compute node whose attributes are not its computation's.
    BadCompute { node: String, why: String },
    /// A vote whose declared inputs are not the ones the links bind.
    ///
    /// `declared` is what the node says it is over and `bound` what arrives:
    /// the two are listed so that a reader can see which is missing.
    VoteInputs {
        node: String,
        declared: Vec<String>,
        bound: Vec<String>,
    },
    /// A source whose records a fixed-length log cannot hold.
    ///
    /// `produces` is what the source's records are, where the configuration
    /// says: `None` is a source whose record length nothing states, which a
    /// fixed-length log cannot take either.
    LogSourceMismatch {
        log: String,
        source: String,
        wanted: u32,
        produces: Option<u32>,
    },
    /// A node that does not say what its type needs, or says something its
    /// type does not know.
    ///
    /// `why` is the reason in the words of the rules that have been tested
    /// against real buses -- see [`crate::graph::reach::reach_of`] -- so that
    /// the ground check refuses a node for exactly what the flight software
    /// would refuse it for, and says so with the file and the line.
    ///
    /// This check is why the editor can be lazy. An editor that required every
    /// field before it would let you leave the keyboard is an editor that
    /// fights a person working out what they are describing; what it owes
    /// instead is that whatever *is* entered is valid. Requiring that it all be
    /// entered belongs here, where the complaint can name the file, the line
    /// and the attribute.
    BadNode { node: String, why: String },
    /// A string or bytes that states no most: `bytes` where `bytes(256)`
    /// would say how large a datum of it may be.
    ///
    /// Not wrong, as the configuration still says what it carries, but
    /// unfinished, as what carries it cannot then be sized by it, and is
    /// held to the most any datum may be. So it is a warning, as an
    /// unfinished node is, and unlike an unfinished node it does not stop
    /// tcspecial: see [`Problem::refused_aboard`]. `attribute` is where it
    /// is said, `said` what is said there, and `most` the most any datum
    /// may be, which it is held to.
    Unbounded {
        node: String,
        attribute: String,
        said: String,
        most: usize,
    },
    /// A device or app node whose `world-out` carries `bytes` because it
    /// states no type, and that says nothing else that bounds it: no
    /// `read_size`, no line's `max_length`, an interface that does not.
    ///
    /// Warned of, and run aboard, as [`Problem::Unbounded`] is, for the same
    /// reason: what it sends is held to the most any datum may be (see
    /// [`crate::graph::largest`]), which is `most`.
    Unsized { node: String, most: usize },
    /// A node whose largest datum, as the configuration says it, is more
    /// than one datagram of the gateway's link carries: `bytes` against
    /// `most`. A datum crosses as one datagram, and one larger would be
    /// fragmented or refused, so it is an error. A cFS bus says this its own
    /// way, naming `sbn.max_message`.
    TooLarge {
        node: String,
        bytes: usize,
        most: usize,
    },
    /// A port, message ID, APID or F´ ID that two of the configuration's
    /// links share, or that counting from its base takes past where such a
    /// thing can go.
    ///
    /// Not a node half filled in, as [`Problem::BadNode`] may be, but a
    /// configuration whose every field is answered and which cannot be flown
    /// as it stands: two sources on one port of the ground arrive
    /// interleaved, and a port past 65535 is a socket that cannot be. So it
    /// is an error, which fails tcs-verify, rather than the warning an
    /// unfinished node is. `node` is the one the clash is reported on, and
    /// `why` names what it shares and with whom.
    Clash { node: String, why: String },
    /// Two nodes that want the same device, address, bus place, line or
    /// socket.
    ///
    /// Neither could be opened beside the other. Two nodes on one device file
    /// split its stream between them and each report part of it as though it
    /// were the whole; two at one address cannot both bind it; two at one
    /// place on a bus are each other's answers; two watching one line are a
    /// start that fails at the second, the kernel giving a line to one
    /// request at a time.
    ///
    /// `node` is the one whose claim came second, because the first is the
    /// one that stands: a reader has to change one of the two, and the second
    /// is the one the file can lose without the other becoming unreachable.
    /// `message` names both and what they want.
    ///
    /// What is shared by design is not a claim. A bus is shared and a place on
    /// it is not; a CAN interface is shared and an identifier on it is not; a
    /// GPIO chip is shared and a line of it is not.
    TwoNodesWantOneThing { node: String, message: String },
    /// A configuration with no `tcspecial` section.
    ///
    /// Required, and required rather than defaulted for the reason the beacon
    /// attributes inside it are: where commands are taken and where beacons go
    /// are not questions to be answered by whatever a file was silently given.
    /// A configuration that has not been asked them has not answered them.
    NoTcspecial,
    /// A `tcspecial` section that is there and does not hold together.
    ///
    /// `why` is the reason in the words of the one piece of code that knows
    /// them -- see [`crate::types::CIConfigJson::to_ci_config`] -- so that the
    /// ground check, the editor and the flight software all refuse the same
    /// file for the same stated reason.
    BadTcspecial { why: String },
    /// A device that is read and also written to, and says nothing about
    /// what the writing is for.
    ///
    /// `from` is the node whose data arrives. A device that is read is
    /// written to in order to ask it for a reading, and the bytes that ask are
    /// the `trigger`: a device with none is one the configuration describes
    /// as only read, so a link delivering into it has nowhere to go.
    UntriggeredInput { node: String, from: String },
    /// A datagram device that speaks first, and states an init.
    ///
    /// Over UDP or a Unix datagram socket the device that is read is the end
    /// that speaks first: the vehicle binds and learns where the device is
    /// from what arrives. As the node opens nothing has arrived, so there is
    /// nowhere to write the init to, and the node would fail to open every
    /// time. A device that is only driven is told where it is, and takes one.
    InitBeforeItSpeaks { node: String, protocol: String },
    /// A `sends_from` on a device that does not speak first.
    ///
    /// It says where a device the vehicle learns from what arrives sends
    /// from, so that nothing else is read as it. A device that is asked is
    /// reached at its address and read only from there already, and one that
    /// is only driven is read not at all: either way the attribute is one
    /// nothing reads, which looks like something that was set. `asked` says
    /// which of the two this one is.
    SendsFromSpokenTo { node: String, asked: bool },
    /// A node nothing reads and nothing writes.
    ///
    /// More likely a mistake than an intention: a node with no link at all
    /// does nothing, and a configuration is read by people who want to know
    /// what it does.
    Unconnected { node: String },
    /// A terminal of a node with no link on it, which the node does not mark
    /// optional: see [`terminals::OPTIONAL_MARKS`].
    ///
    /// A warning and never a refusal, aboard or here: a configuration being
    /// built is full of terminals not linked yet, and a sensor whose `moc-in`
    /// nothing drives runs as well as one marked. What the warning is for is
    /// a line somebody meant to draw, which a reader settles by drawing it or
    /// by marking the terminal, and either says what was meant.
    UnlinkedTerminal { node: String, terminal: String },
    /// A line crossing into or out of an included file at a node that file
    /// does not export at that terminal: see [`crate::graph::exports`]. A
    /// line crossing several edges is one problem for each edge whose file
    /// does not export it.
    ///
    /// `from` is the node the line leaves, which is where it is written;
    /// `node` is the end inside the included file, `terminal` its terminal,
    /// and `file` the file's include name.
    NotExported {
        from: String,
        link: String,
        node: String,
        terminal: String,
        file: String,
    },
    /// An `exports` list naming a node that is neither in its file nor in a
    /// subdiagram inside it, or a terminal that node has not got. `file` is the file's path, which is
    /// where the list is.
    BadExport {
        file: std::path::PathBuf,
        terminal: String,
        node: String,
        why: String,
    },
    /// One `unk-` part number under two makers. A number names one part in
    /// the whole configuration, its included files with it, so the same
    /// number under two makers is two parts with one name.
    UnknownPartTwice {
        /// The part number, `unk-3`.
        part: String,
        /// A node of it under one maker, and that maker.
        first: (String, String),
        /// A node of it under another maker, and that maker.
        second: (String, String),
    },
    /// One part given two datasheets: two of its entries, in one file or
    /// two, each giving one, and not the same. A part has one datasheet.
    DatasheetTwice {
        /// Its maker and part.
        part: crate::graph::PartOf,
        /// A node of it, and the datasheet its entry gives.
        first: (String, String),
        /// A node of it under another entry, and the other datasheet.
        second: (String, String),
    },
    /// A device at an I2C address its part cannot answer at.
    NotAtPartAddress {
        /// The node.
        node: String,
        /// Its maker and part.
        part: crate::graph::PartOf,
        /// The address it gives.
        address: u32,
        /// The addresses the part can answer at, in words.
        allowed: String,
    },
    /// A register-mapped device names a register its part does not have,
    /// gives one a size not its own, or writes one the part does not let be
    /// written.
    NotPartRegister {
        /// The node.
        node: String,
        /// Its maker and part.
        part: crate::graph::PartOf,
        /// The list naming it: `setup` or `reads`.
        list: &'static str,
        /// What is wrong, naming the register and the part.
        why: String,
    },
}

impl Graph {
    /// What is wrong with the makers and parts the device nodes are written
    /// under, across every file of the configuration: an `unk-` number under
    /// two makers, and an I2C device at an address its part cannot answer
    /// at. What each one file may say is its readers' to check, as it is
    /// read; these need the whole configuration.
    ///
    /// # Returns
    ///
    /// Each problem, in node-name order.
    fn parts_problems(&self) -> Vec<Problem> {
        use crate::node::chip;
        use crate::types::DHType;
        let mut problems = Vec::new();
        let mut unknown: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
        let mut sheets: BTreeMap<&crate::graph::PartOf, (&str, &str)> =
            BTreeMap::new();
        for (node, part) in &self.parts {
            if let Some(address) = self.datasheets.get(node) {
                let here = (node.as_str(), address.as_str());
                let first = *sheets.entry(part).or_insert(here);
                if first.1 != here.1 {
                    problems.push(Problem::DatasheetTwice {
                        part: part.clone(),
                        first: (first.0.to_string(), first.1.to_string()),
                        second: (node.clone(), address.clone()),
                    });
                }
            }
            if chip::unk_number(&part.part).is_some() {
                let here = (node.as_str(), part.manufacturer.as_str());
                let first = *unknown.entry(part.part.as_str()).or_insert(here);
                if first.1 != here.1 {
                    problems.push(Problem::UnknownPartTwice {
                        part: part.part.clone(),
                        first: (first.0.to_string(), first.1.to_string()),
                        second: (node.clone(), part.manufacturer.clone()),
                    });
                }
                continue;
            }
            let Some(known) = chip::known(&part.manufacturer, &part.part)
            else {
                continue;
            };
            let Some(found) = self.nodes.iter().find(|n| &n.name == node)
            else {
                continue;
            };
            let on_i2c = DHType::from_spelling(&found.node_type)
                .is_some_and(|kind| kind.reached_as() == DHType::I2c);
            problems.extend(
                Self::register_problems(found, known).into_iter().map(
                    |(list, why)| Problem::NotPartRegister {
                        node: node.clone(),
                        part: part.clone(),
                        list,
                        why,
                    },
                ),
            );
            // An address that does not read is the type's own check to
            // refuse, with its own message; only one that reads is held to
            // the part.
            let Some(address) = found
                .attributes
                .get("address")
                .and_then(|text| crate::whole::whole_u32(text.as_str()).ok())
            else {
                continue;
            };
            if on_i2c && !chip::answers_at(known, address as u16) {
                let allowed: Vec<String> = known
                    .i2c_addresses
                    .iter()
                    .map(|&(low, high)| {
                        if low == high {
                            format!("{low:#04x}")
                        } else {
                            format!("{low:#04x} to {high:#04x}")
                        }
                    })
                    .collect();
                problems.push(Problem::NotAtPartAddress {
                    node: node.clone(),
                    part: part.clone(),
                    address,
                    allowed: allowed.join(" or "),
                });
            }
        }
        problems
    }

    /// What is wrong with a register-mapped device's registers, against
    /// its part's. A list that does not read is the node's own check to
    /// refuse, with its own message; only one that reads is held to the
    /// part.
    ///
    /// # Arguments
    ///
    /// * `found` - The node.
    /// * `known` - What TCS knows of its part.
    ///
    /// # Returns
    ///
    /// Each list and what is wrong with it, in the order written.
    fn register_problems(
        found: &crate::graph::Node,
        known: &crate::node::chip::Part,
    ) -> Vec<(&'static str, String)> {
        use crate::node::chip::register_refused;
        use crate::node::device::i2c::{reads_of, setup_of};
        let mut problems = Vec::new();
        let said = |list: &str| found.attributes.get(list).map(|v| v.as_str());
        if let Some(Ok(setup)) =
            said("setup").map(|text| setup_of(&found.name, text))
        {
            for write in setup {
                let bytes = write.value.len() as u8;
                if let Some(why) =
                    register_refused(known, write.register, bytes, true)
                {
                    problems.push(("setup", why));
                }
            }
        }
        if let Some(Ok(reads)) =
            said("reads").map(|text| reads_of(&found.name, text))
        {
            for read in reads {
                if let Some(why) =
                    register_refused(known, read.register, read.bytes, false)
                {
                    problems.push(("reads", why));
                }
            }
        }
        problems
    }
}

impl Problem {
    /// What this problem is about, for working out which line to report it on.
    ///
    /// The same `About` the simulator file's problems use, because the question
    /// is the same: where in the file is the thing called this. `tcs-verify`
    /// scans the text for it -- a line number cannot be had from a parsed
    /// document, and carrying one through every struct here would put the
    /// file's shape into types that exist so two formats can describe one
    /// thing.
    ///
    /// # Returns
    ///
    /// The node, group or section the problem is reported on.
    pub fn about(&self) -> About {
        match self {
            Problem::DuplicateNode { name } => About::Node(name.clone()),
            Problem::UnknownPartTwice { second, .. } => {
                About::Node(second.0.clone())
            }
            Problem::DatasheetTwice { second, .. } => {
                About::Node(second.0.clone())
            }
            Problem::NotAtPartAddress { node, .. } => About::Node(node.clone()),
            Problem::NotPartRegister { node, .. } => About::Node(node.clone()),
            Problem::NamelessNode => About::Section("nodes"),
            Problem::UnknownType { node, .. } => About::Node(node.clone()),
            Problem::NotBuilt { node, .. } => About::Node(node.clone()),
            Problem::DuplicateGroup { name } => About::NodeGroup(name.clone()),
            Problem::EmptyGroup { group } => About::NodeGroup(group.clone()),
            Problem::BadInterval { group, .. } => {
                About::NodeGroup(group.clone())
            }
            // A link's problem is reported on the node it leaves, which is
            // where the link is written: a link is an attribute of that node.
            Problem::NoSuchNode { from, .. } => About::Node(from.clone()),
            Problem::SelfLink { node } => About::Node(node.clone()),
            Problem::NoSuchGroup { node, .. } => About::Node(node.clone()),
            Problem::IntervalInAGroup { node, .. } => About::Node(node.clone()),
            Problem::ReadDelayWithoutTrigger { node }
            | Problem::RateOnASender { node, .. }
            | Problem::NoPollingInterval { node, .. } => {
                About::Node(node.clone())
            }
            Problem::InputBoundTwice { node, .. } => About::Node(node.clone()),
            // And so is a terminal's problem, and a crossed link's.
            Problem::BadTerminal { from, .. } => About::Node(from.clone()),
            Problem::CrossedStreams { from, .. } => About::Node(from.clone()),
            Problem::DuplicateLink { from, .. } => About::Node(from.clone()),
            Problem::NodeOnNoLink { node, .. } => About::Node(node.clone()),
            Problem::NoSuchTarget { .. }
            | Problem::NoAttributeNamed { .. }
            | Problem::AttributeTooLong { .. } => About::Section("commands"),
            Problem::NotAGatewayLink { from } => About::Node(from.clone()),
            Problem::BindingTwice { .. } => About::Section("commands"),
            Problem::Unconnected { node } => About::Node(node.clone()),
            Problem::UnlinkedTerminal { node, .. } => About::Node(node.clone()),
            // On the line, where the line is written: the fix may as well be
            // drawing it to another node as exporting this one.
            Problem::NotExported { from, .. } => About::Node(from.clone()),
            Problem::BadExport { .. } => About::Section("exports"),
            // On the device and not on the source: the source is right
            // about where it sends, and the device is where the trigger
            // would have to be written.
            Problem::UntriggeredInput { node, .. } => About::Node(node.clone()),
            Problem::InitBeforeItSpeaks { node, .. } => {
                About::Node(node.clone())
            }
            Problem::SendsFromSpokenTo { node, .. } => {
                About::Node(node.clone())
            }
            Problem::TwoNodesWantOneThing { node, .. } => {
                About::Node(node.clone())
            }
            // The section, where there is one to point at. A missing section
            // has no line of its own and is reported on the file, which is
            // where it would have to be written.
            Problem::NoTcspecial | Problem::BadTcspecial { .. } => {
                About::Section("tcspecial")
            }
            Problem::BadNode { node, .. } => About::Node(node.clone()),
            Problem::Unbounded { node, .. } => About::Node(node.clone()),
            Problem::Unsized { node, .. } => About::Node(node.clone()),
            Problem::TooLarge { node, .. } => About::Node(node.clone()),
            Problem::Clash { node, .. } => About::Node(node.clone()),
            Problem::BadLog { node, .. } => About::Node(node.clone()),
            Problem::LogNameTooLong { node, .. } => About::Node(node.clone()),
            Problem::BadCompute { node, .. } => About::Node(node.clone()),
            Problem::VoteInputs { node, .. } => About::Node(node.clone()),
            // Reported on the source and not on the log: the log is right
            // about what it wants, and the source is the thing a reader will
            // have to change or unlink.
            Problem::LogSourceMismatch { source, .. } => {
                About::Node(source.clone())
            }
        }
    }

    /// Whether this is a configuration that is wrong or one that is
    /// unfinished. See [`Severity`], which has the argument.
    ///
    /// # Returns
    ///
    /// [`Severity::Warning`] for a node's attributes not all in yet or a node
    /// with nothing joined to it, and [`Severity::Error`] for everything else.
    pub fn severity(&self) -> Severity {
        match self {
            // The attributes of a node: not all in yet is what an editor
            // leaves between one edit and the next. A value that is there and
            // wrong is counted with them rather than apart, because what says
            // which is a sentence written by whichever node type knows -- and
            // a reader of either has the same thing to do, which is open that
            // node and look at its words.
            Problem::BadNode { .. }
            | Problem::BadCompute { .. }
            | Problem::BadLog { .. }
            // And a node with nothing joined to it, which is a line somebody
            // has not drawn yet.
            | Problem::NodeOnNoLink { .. }
            | Problem::Unconnected { .. }
            | Problem::UnlinkedTerminal { .. }
            // And a string or bytes whose most is not yet written.
            | Problem::Unbounded { .. }
            | Problem::Unsized { .. } => Severity::Warning,
            _ => Severity::Error,
        }
    }

    /// Whether tcspecial refuses to run a configuration with this problem.
    ///
    /// Every problem but two stops it: a configuration that is wrong, or
    /// that has not finished saying what a node needs, is one the vehicle
    /// cannot run as it stands. A string or bytes with no most is one
    /// exception, which tcspecial says in its log and runs: it still says
    /// what it carries, and is held to the most any datum may be. A terminal
    /// left unlinked and not marked is the other: an unused terminal does
    /// nothing aboard, and the mark is for a reader, not for the vehicle.
    ///
    /// # Returns
    ///
    /// False for [`Problem::Unbounded`], [`Problem::Unsized`] and
    /// [`Problem::UnlinkedTerminal`], and true for everything else.
    pub fn refused_aboard(&self) -> bool {
        !matches!(
            self,
            Problem::Unbounded { .. }
                | Problem::Unsized { .. }
                | Problem::UnlinkedTerminal { .. }
        )
    }

    /// What to print, one problem per line.
    ///
    /// # Returns
    ///
    /// The problem, as a sentence for a reader of the configuration.
    pub fn describe(&self) -> String {
        match self {
            Problem::DuplicateNode { name } => {
                format!("two nodes are called \"{name}\"")
            }
            Problem::DuplicateGroup { name } => {
                format!("two groups are called \"{name}\"")
            }
            Problem::UnknownPartTwice {
                part,
                first,
                second,
            } => format!(
                "part {part} is under manufacturer {} for node \"{}\" and \
                 under manufacturer {} for node \"{}\": an unknown part's \
                 number names one part in the whole configuration, so give \
                 one of them a number of its own, one more than the highest \
                 in use",
                first.1, first.0, second.1, second.0
            ),
            Problem::DatasheetTwice {
                part,
                first,
                second,
            } => {
                format!(
                "part {} of manufacturer {} is given datasheet {} where node \
                 \"{}\" is, and {} where node \"{}\" is: a part has one \
                 datasheet, so give the same in both, or leave one out",
                part.part, part.manufacturer, first.1, first.0, second.1,
                second.0
            )
            }
            Problem::NotAtPartAddress {
                node,
                part,
                address,
                allowed,
            } => format!(
                "node \"{node}\" is at address {address:#04x}, and a {} {} \
                 answers only at {allowed}: give it one of those, or put it \
                 under the part it is",
                part.manufacturer, part.part
            ),
            Problem::NotPartRegister {
                node,
                part,
                list,
                why,
            } => format!(
                "node \"{node}\" is a {} {}, and its {list} is wrong: {why}",
                part.manufacturer, part.part
            ),
            Problem::EmptyGroup { group } => {
                format!("group \"{group}\" has no nodes in it")
            }
            Problem::NamelessNode => "a node has no name".to_string(),
            Problem::NotBuilt { node, node_type } => {
                crate::graph::built::not_built_message(node, node_type)
            }
            Problem::UnknownType { node, node_type } => {
                use crate::graph::{types_in, Section};
                let listed = |section| types_in(section).join(", ");
                // The null node is gone, and a file written before it went
                // says `type: null` -- which YAML, unquoted, reads as nothing
                // at all. Either way the reader is told what replaced it, it
                // being the one type a file can name that once was one.
                let was_null = if node_type == "null" || node_type.is_empty() {
                    " The null node, which took both streams, is gone: write \
                     null-gateway or null-device for a node that drops the \
                     one stream it takes, or tee-gateway or tee-device for \
                     one that sends it on both ways."
                } else {
                    ""
                };
                format!(
                    "\"{node}\": there is no node type called \"{node_type}\"\
                     .{was_null} Write one of these: in gateway, {}; in \
                     vehicle, {}; in devices, {}",
                    listed(Section::Gateway),
                    listed(Section::Vehicle),
                    listed(Section::Devices)
                )
            }
            Problem::NoSuchNode { link, missing, .. } => {
                format!("{link}: there is no node called \"{missing}\"")
            }
            Problem::SelfLink { node } => {
                format!("\"{node}\" is linked to itself")
            }
            Problem::NoSuchGroup { node, group } => {
                format!(
                    "\"{node}\" is in group \"{group}\", which is not there"
                )
            }
            Problem::BadInterval { group, why } => {
                format!("group \"{group}\": {why}")
            }
            Problem::IntervalInAGroup {
                node,
                group,
                attribute,
            } => format!(
                "\"{node}\" states {attribute} and is in group \"{group}\", \
                 which says when it is read"
            ),
            Problem::ReadDelayWithoutTrigger { node } => format!(
                "\"{node}\" states read_delay and has no trigger: that is how \
                 long to wait between asking and reading, and nothing asks it"
            ),
            Problem::RateOnASender { node, node_type } => format!(
                "\"{node}\" states polling_interval and has no trigger, and a \
                 {node_type} device sends when it has something: its data is \
                 read as it arrives, so there is nothing to poll. Take \
                 polling_interval out or, if the device has to be asked, \
                 state a trigger as well"
            ),
            Problem::NoPollingInterval { node, why } => {
                let why = match why {
                    Polled::Quiet(node_type) => format!(
                        "a device of type {node_type} says nothing until it \
                         is read"
                    ),
                    Polled::Asked => "it sends only when its trigger asks it \
                                      to"
                    .to_string(),
                    Polled::Wave => "a rectangular wave is sent only when it \
                                     is read"
                        .to_string(),
                };
                format!(
                    "\"{node}\" does not say how often it is to be polled: \
                     {why}. Give it a polling_interval, such as \
                     polling_interval: \"1 s\", or put it in a group, whose \
                     polling_interval it then has"
                )
            }
            Problem::InputBoundTwice { node, input } => {
                format!("two links arrive at \"{node}.{input}\"")
            }
            Problem::BadTerminal { link, why, .. } => format!("{link}: {why}"),
            Problem::CrossedStreams {
                link,
                leaves,
                arrives,
                ..
            } => format!(
                "{link}: it leaves by \"{leaves}\" and arrives at \"{arrives}\"\
                 , which are opposite ways for the data to be going -- one end \
                 of this link is drawn backwards"
            ),
            Problem::NodeOnNoLink { node, node_type } => format!(
                "\"{node}\" is a {node_type} node with no link on it: a \
                 device or a ground link needs a data sink or a data source, \
                 or there is nothing for it to do"
            ),
            Problem::DuplicateLink { from, to } => format!(
                "\"{from}\" is linked to \"{to}\" twice: one link is one \
                 delivery, and the second is a datum sent again with nothing \
                 in the drawing to show it"
            ),
            Problem::NoSuchTarget { sets } => {
                format!("a command sets \"{sets}\", and there is no such node")
            }
            Problem::NoAttributeNamed { sets } => format!(
                "a command sets \"{sets}\", which names no attribute: a \
                 binding is written node.attribute"
            ),
            Problem::AttributeTooLong { sets } => format!(
                "a command sets \"{sets}\", whose attribute is longer than the \
                 {} bytes a SET_NODE carries, so the ground could never name \
                 it: give the attribute a shorter name",
                crate::ATTRIBUTE_BYTES
            ),
            Problem::NotAGatewayLink { from } => format!(
                "a command arrives on \"{from}\", which is not a gateway node \
                 -- commands come from what the vehicle answers to"
            ),
            Problem::BindingTwice { from, sets } => format!(
                "the binding of {sets} to commands from \"{from}\" is written \
                 twice: one binding is one entry"
            ),
            Problem::Unconnected { node } => format!(
                "\"{node}\" has no link to or from it, so nothing reaches it \
                 and nothing reads it"
            ),
            Problem::UnlinkedTerminal { node, terminal } => format!(
                "\"{node}\" has nothing linked to its {terminal}: draw the \
                 link it was meant to have, or, if the {terminal} is meant to \
                 be left unused, mark it so on the node with \
                 {terminal}-optional: true"
            ),
            Problem::NotExported {
                link,
                node,
                terminal,
                file,
                ..
            } => format!(
                "{link}: \"{node}\" is in {file}, which does not export its \
                 {terminal}: add \"{node}\" to {terminal} under exports \
                 there, or draw the line to a node that file exports"
            ),
            Problem::BadExport {
                terminal,
                node,
                why,
                ..
            } => format!(
                "exports: {terminal} names \"{node}\", which {why}: take it \
                 out of the list, or correct the name"
            ),
            // The reason already names the node: see reach_of, whose
            // complaints are written to be read on their own.
            Problem::BadNode { why, .. } => why.clone(),
            Problem::Clash { why, .. } => why.clone(),
            Problem::TwoNodesWantOneThing { message, .. } => message.clone(),
            Problem::NoTcspecial => "this configuration has no tcspecial \
                 section, so nothing says where commands are taken, where \
                 beacons go or where the telemetry log is written"
                .to_string(),
            Problem::BadTcspecial { why } => format!("tcspecial: {why}"),
            Problem::InitBeforeItSpeaks { node, protocol } => format!(
                "\"{node}\" states an init and is read over {protocol} with no \
                 trigger, so the device speaks first and the vehicle learns \
                 where it is from what arrives: as the node opens nothing has, \
                 so there is nowhere to write the init. Give it a trigger, and \
                 the vehicle reaches it at its address; reach it over a stream \
                 (tcp or unix_stream); or take init out"
            ),
            Problem::SendsFromSpokenTo { node, asked: true } => format!(
                "\"{node}\" states sends_from and a trigger: it is asked, so \
                 the vehicle reaches it at its address and reads only what \
                 comes from there already. Take sends_from out"
            ),
            Problem::SendsFromSpokenTo { node, asked: false } => format!(
                "\"{node}\" states sends_from, and nothing is read from it: it \
                 is only driven, so where it sends from is read by nothing. \
                 Take sends_from out"
            ),
            Problem::UntriggeredInput { node, from } => format!(
                "\"{from}\" is delivered to \"{node}\", which states no \
                 trigger: what is written to a device that is read is what \
                 asks it for a reading, so a device with no trigger is one \
                 nothing may be delivered to"
            ),
            Problem::BadLog { node, why } => format!("log \"{node}\": {why}"),
            // The reason names the node already.
            Problem::LogNameTooLong { why, .. } => why.clone(),
            // The reason already names the node and the computation: see
            // crate::node::vehicle::compute::params_of.
            Problem::BadCompute { why, .. } => why.clone(),
            Problem::VoteInputs {
                node,
                declared,
                bound,
            } => format!(
                "\"{node}\" votes over {} and the links bind {}: a vote whose \
                 inputs are not the ones that arrive is a vote over the wrong \
                 readings",
                said(declared),
                said(bound)
            ),
            Problem::Unbounded {
                node,
                attribute,
                said,
                most,
            } => format!(
                "\"{node}\": {attribute} is {said}, which states no most: \
                 write it as {said}(<most>), the most bytes one may hold, \
                 so that what carries it is sized by it rather than held to \
                 the most any datum may be, {most} bytes"
            ),
            Problem::TooLarge { node, bytes, most } => format!(
                "\"{node}\" can send {bytes} bytes at once, and the most one \
                 datagram of the gateway's link carries is {most}: a datum \
                 crosses as one datagram, so give it a smaller read_size, \
                 max_length or most"
            ),
            Problem::Unsized { node, most } => format!(
                "\"{node}\" states no world-out-type, so it sends bytes, and \
                 says nothing that bounds them: give it a world-out-type of \
                 bytes(<most>), or a read_size, so that what carries its \
                 data is sized by it rather than held to the most any datum \
                 may be, {most} bytes"
            ),
            Problem::LogSourceMismatch {
                log,
                source,
                wanted,
                produces: Some(produces),
            } => format!(
                "\"{source}\" produces records of {produces} bytes and log \"\
                 {log}\" holds records of exactly {wanted}: a fixed-length log \
                 cannot hold both"
            ),
            Problem::LogSourceMismatch {
                log,
                source,
                wanted,
                produces: None,
            } => format!(
                "log \"{log}\" holds records of exactly {wanted} bytes, and \
                 nothing says how long \"{source}\"'s records are: a \
                 fixed-length log takes only sources whose length the \
                 configuration states, and a computation's length is its \
                 function's rather than the file's"
            ),
        }
    }
}

/// A list of names, as a complaint says one.
///
/// "in0, in1 and in2", and "nothing" for an empty list: a sentence that said
/// "the links bind " and stopped would read as a sentence that had lost a
/// word.
///
/// # Arguments
///
/// * `names` - The names, in the order to list them.
///
/// # Returns
///
/// The names quoted and joined with commas and "and", or "nothing".
fn said(names: &[String]) -> String {
    match names.len() {
        0 => "nothing".to_string(),
        1 => format!("\"{}\"", names[0]),
        _ => {
            let (last, rest) = names.split_last().expect("more than one");
            format!(
                "{} and \"{last}\"",
                rest.iter()
                    .map(|name| format!("\"{name}\""))
                    .collect::<Vec<String>>()
                    .join(", ")
            )
        }
    }
}

/// What is wrong with a `tcspecial` section, if anything.
///
/// Two rounds of rules, and both of them somebody else's. What the section may
/// say and whether it says it is in parameters.rs; what the values have to be
/// -- an address and a port wherever one is named, two links that are not one
/// socket -- is in the struct the command interpreter itself reads.
///
/// Flat, prefixes and all, which is how the rules and the complaints name an
/// attribute: the file's shape is the file's business. See
/// `parameters::flatten`.
///
/// # Arguments
///
/// * `said` - The section's attributes, as the file nests them.
///
/// # Returns
///
/// The kind of gateway the vehicle answers to, where the section reads.
///
/// # Errors
///
/// What is wrong with the section: an attribute missing, misplaced or
/// unknown, or a value the command interpreter's configuration refuses.
fn section_refusal(
    said: &BTreeMap<String, crate::graph::parameters::Parameter>,
) -> Result<crate::gateway::GatewayKind, String> {
    let flat = crate::graph::parameters::flatten(said);
    Ok(crate::graph::parameters::ci_config_of(&flat)?
        .to_ci_config()?
        .gateway)
}

/// What is wrong with a node of `node_type` in a configuration that answers to
/// `kind`, or `None` where nothing is: a type that is no gateway's, or one of
/// the kind's own.
///
/// # Arguments
///
/// * `kind`      - The kind of gateway the configuration answers to.
/// * `node_type` - The node's type.
///
/// # Returns
///
/// What to say, if `node_type` is a gateway of another kind; `None`
/// otherwise.
fn gateway_stray(
    kind: crate::gateway::GatewayKind,
    node_type: &str,
) -> Option<String> {
    let of = crate::gateway::GatewayKind::of_node_type(node_type)?;
    (of != kind).then(|| {
        format!(
            "a {node_type} node is a {of} gateway, and this configuration's \
             tcspecial.gateway is {kind}: a vehicle answers to one kind, so \
             change the node or the section"
        )
    })
}

impl Graph {
    /// Every terminal of every node with nothing linked to it, and whether
    /// the node means it to be so.
    ///
    /// The one statement of what an unlinked terminal is: the check warns
    /// of those not optional, and tcs-cfge lists them all, the optional ones
    /// after. A command binding counts as a link at the `moc-out` of the
    /// gateway node it arrives on and at the `moc-in` of the node it sets,
    /// and a device reporting over the `tcspecial` section's device
    /// telemetry as one at its `world-out`: each is a link the configuration
    /// describes rather than draws.
    ///
    /// A node none of whose terminals is used at all is left out: it has a
    /// warning of its own, as a whole -- [`Problem::NodeOnNoLink`] or
    /// [`Problem::Unconnected`] -- and one for each terminal besides would
    /// say one thing several times. So is a node whose terminals are its own
    /// rules' business, a log and a computation other than a rectangular
    /// wave: see [`terminals::terminals_for`].
    ///
    /// # Returns
    ///
    /// Each unlinked terminal, in the order of the nodes and then of each
    /// node's sinks and sources.
    pub fn unlinked_terminals(&self) -> Vec<UnlinkedTerminal> {
        let mut used: BTreeSet<(&str, &str)> = BTreeSet::new();
        for link in &self.links {
            let origin = link.origin();
            if let Some(node) = self.node(&origin.node) {
                if let Ok(Some(terminal)) = terminals::terminal_at(
                    &node.node_type,
                    terminals::function_of(node),
                    origin.input.as_deref(),
                    false,
                ) {
                    used.insert((
                        node.name.as_str(),
                        terminals::named(&terminal),
                    ));
                }
            }
            for destination in link.to.each() {
                let Destination { node, input } =
                    Destination::parse(destination);
                if let Some(at) = self.node(&node) {
                    if let Ok(Some(terminal)) = terminals::terminal_at(
                        &at.node_type,
                        terminals::function_of(at),
                        input.as_deref(),
                        true,
                    ) {
                        used.insert((
                            at.name.as_str(),
                            terminals::named(&terminal),
                        ));
                    }
                }
            }
        }
        for binding in &self.commands {
            if let Some(node) = self.node(&binding.from) {
                used.insert((node.name.as_str(), "moc-out"));
            }
            if let Some(node) = self.node(&binding.target().node) {
                used.insert((node.name.as_str(), "moc-in"));
            }
        }
        if let Ok(links) = crate::graph::telemetry::of(self) {
            for link in links.iter().filter(|l| {
                l.via == crate::graph::telemetry::Via::DeviceTelemetry
            }) {
                if let Some(node) = self.node(&link.source) {
                    used.insert((node.name.as_str(), "world-out"));
                }
            }
        }

        let mut unlinked = Vec::new();
        for node in &self.nodes {
            let Some(has) = terminals::terminals_for(
                &node.node_type,
                terminals::function_of(node),
            ) else {
                continue;
            };
            let name = node.name.as_str();
            let all = || has.sinks.iter().chain(has.sources);
            if name.trim().is_empty()
                || !all().any(|terminal| used.contains(&(name, *terminal)))
            {
                continue;
            }
            for terminal in all() {
                if !used.contains(&(name, *terminal)) {
                    unlinked.push(UnlinkedTerminal {
                        node: node.name.clone(),
                        terminal,
                        optional: terminals::is_optional(node, terminal),
                    });
                }
            }
        }
        unlinked
    }

    /// Finds what is wrong with the included files' `exports`, and with the
    /// lines that cross into and out of those files: see
    /// [`crate::graph::exports`].
    ///
    /// A line crossing between two files is held, at each of its ends, to
    /// the `exports` of every subdiagram it enters to reach that end: each
    /// one around that end's file and not around the other's, from the
    /// end's own file outwards, at the terminal it touches there. A line
    /// from the top page to a node two subdiagrams deep is held to both;
    /// one between two files of the same subdiagram, to neither of its
    /// edges. The top file has no `exports` and holds nothing. Each list is
    /// held to its file: every node it names is a node of that file, or of
    /// a subdiagram inside it at any depth, with the terminal it is listed
    /// under.
    ///
    /// # Returns
    ///
    /// The problems, in the order the links and the files are held.
    fn exports_problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();

        for (name, exports) in &self.exports {
            let Some(file) = self
                .files
                .iter()
                .find(|file| self.include_name(file).as_ref() == Some(name))
            else {
                continue;
            };
            for (terminal, nodes) in exports.each() {
                for node in nodes {
                    let why = match self.node(node) {
                        None => Some("is not a node".to_string()),
                        Some(_)
                            if !self.homes.get(node).is_some_and(|home| {
                                self.subdiagrams_around(home).contains(name)
                            }) =>
                        {
                            Some(
                                "is in neither this file nor a subdiagram \
                                 inside it"
                                    .to_string(),
                            )
                        }
                        Some(found) => terminals::terminals_for(
                            &found.node_type,
                            terminals::function_of(found),
                        )
                        .filter(|t| {
                            !t.sinks.contains(&terminal)
                                && !t.sources.contains(&terminal)
                        })
                        .map(|_| {
                            format!(
                                "is a {} and has no {terminal}",
                                found.node_type
                            )
                        }),
                    };
                    if let Some(why) = why {
                        problems.push(Problem::BadExport {
                            file: file.clone(),
                            terminal: terminal.to_string(),
                            node: node.clone(),
                            why,
                        });
                    }
                }
            }
        }

        for link in &self.links {
            let origin = link.origin();
            let Some(leaving) = self.node(&origin.node) else {
                continue;
            };
            // A computation's end may name one of its own inputs or
            // outputs, a vote's `in0`, which is no terminal: an export is
            // of one of the four, so such an end is taken as the terminal
            // the other end's stream pairs with, as an unnamed one is.
            let leaves = terminals::terminal_at(
                &leaving.node_type,
                terminals::function_of(leaving),
                origin.input.as_deref(),
                false,
            )
            .ok()
            .flatten()
            .filter(|t| terminals::stream_of(t).is_some());
            for destination in link.to.each() {
                let Destination { node, input } =
                    Destination::parse(destination);
                let Some(arriving) = self.node(&node) else {
                    continue;
                };
                let arrives = terminals::terminal_at(
                    &arriving.node_type,
                    terminals::function_of(arriving),
                    input.as_deref(),
                    true,
                )
                .ok()
                .flatten()
                .filter(|t| terminals::stream_of(t).is_some());
                // A computation's terminals are its own business, so either
                // end may be unnamed: then it is the one the other end's
                // stream pairs with, a reading arriving at a `world-in`.
                let leaves = leaves.clone().or_else(|| {
                    arrives
                        .as_deref()
                        .and_then(terminals::answers)
                        .map(str::to_string)
                });
                let arrives = arrives.or_else(|| {
                    leaves
                        .as_deref()
                        .and_then(terminals::answers)
                        .map(str::to_string)
                });
                let (Some(from_file), Some(to_file)) =
                    (self.homes.get(&origin.node), self.homes.get(&node))
                else {
                    continue;
                };
                if from_file == to_file {
                    continue;
                }
                let (from_around, to_around) = (
                    self.subdiagrams_around(from_file),
                    self.subdiagrams_around(to_file),
                );
                for (end, around, other, terminal) in [
                    (&origin.node, &from_around, &to_around, &leaves),
                    (&node, &to_around, &from_around, &arrives),
                ] {
                    let Some(terminal) = terminal else {
                        continue;
                    };
                    // Every edge the line crosses to reach this end: each
                    // subdiagram around it that is not also around the
                    // other end, innermost first.
                    for name in around.iter().filter(|n| !other.contains(n)) {
                        let exported = self
                            .exports
                            .get(name)
                            .is_some_and(|e| e.exports(end, terminal));
                        if !exported {
                            problems.push(Problem::NotExported {
                                from: origin.node.clone(),
                                link: format!(
                                    "\"{}\" to \"{destination}\"",
                                    link.from
                                ),
                                node: end.clone(),
                                terminal: terminal.clone(),
                                file: name.clone(),
                            });
                        }
                    }
                }
            }
        }
        problems
    }
}

impl Graph {
    /// What would not fit in a cFS packet on the bus a configuration answers
    /// to: a source whose largest datum, with the packet's headers, is more
    /// than `sbn.max_message`, or the longest command, answer or beacon.
    ///
    /// Refused where the file is read rather than cut short or dropped as it
    /// is sent: SBN drops a message longer than this on arrival, and says so
    /// only in an event on the cFS side.
    ///
    /// # Returns
    ///
    /// Each node, or `None` for what is the section's, with what to say
    /// about it. Nothing for a configuration whose links are sockets.
    fn too_large_for_the_bus(&self) -> Vec<(Option<String>, String)> {
        let Some(section) = self.tcspecial.as_ref() else {
            return Vec::new();
        };
        let Ok(ci) = crate::graph::parameters::ci_config_of(
            &crate::graph::parameters::flatten(section),
        )
        .and_then(|json| json.to_ci_config()) else {
            return Vec::new();
        };
        let Some(bus) = ci.bus() else {
            return Vec::new();
        };
        let most = bus.sbn.max_message as usize;
        let header = crate::cfs::HEADER_BYTES;
        let mut too_large = Vec::new();
        let mut seen = BTreeSet::new();
        for link in crate::graph::telemetry::of(self).unwrap_or_default() {
            if link.msgid().is_none() || !seen.insert(link.source.clone()) {
                continue;
            }
            let Some(node) = self.node(&link.source) else {
                continue;
            };
            // Its largest datum, as everything sized by it asks.
            let largest =
                crate::graph::largest::largest_datum(self, node).bytes;
            if largest + header > most {
                too_large.push((
                    Some(node.name.clone()),
                    format!(
                        "\"{}\" can produce {largest} bytes at once, which \
                         with the {header} bytes of a cFS packet's headers is \
                         {} bytes, and sbn.max_message is {most}: SBN drops \
                         a message longer than that on arrival, so give the \
                         node a smaller read_size or max_length, or check \
                         that sbn.max_message is the cFS build's \
                         CFE_MISSION_SB_MAX_SB_MSG_SIZE",
                        node.name,
                        largest + header
                    ),
                ));
            }
        }
        for (what, size) in [
            ("the longest command", crate::link::COMMAND_BYTES),
            ("the longest answer", crate::link::ANSWER_BYTES),
            ("the beacon", crate::beacon::BEACON_BYTES),
        ] {
            if size + header > most {
                too_large.push((
                    None,
                    format!(
                        "sbn.max_message is {most}, and {what} is {} bytes \
                         with a cFS packet's headers: give the cFS build's \
                         CFE_MISSION_SB_MAX_SB_MSG_SIZE, which is 32768 in \
                         cFE's example",
                        size + header
                    ),
                ));
            }
        }
        too_large
    }

    /// Whether the `tcspecial` section is there and reads, which is what
    /// decides whether a refusal that names no node is the section's own
    /// complaint said a second time.
    fn tcspecial_reads(&self) -> bool {
        self.tcspecial
            .as_ref()
            .is_some_and(|said| section_refusal(said).is_ok())
    }

    /// Everything wrong with this configuration.
    ///
    /// Empty means it can be flown as far as this can tell. What it cannot
    /// tell is whatever depends on a node type's own rules -- whether a log's
    /// sources suit its format, whether a compute function has the parameters
    /// it wants -- which belong to the type and are checked where the type is.
    ///
    /// # Returns
    ///
    /// Every problem found, errors and warnings alike.
    pub fn check(&self) -> Vec<Problem> {
        let mut problems = Vec::new();

        // Names first: everything after this assumes a name means one node.
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for node in &self.nodes {
            if node.name.trim().is_empty() {
                problems.push(Problem::NamelessNode);
                continue;
            }
            *seen.entry(node.name.as_str()).or_insert(0) += 1;
            if !crate::graph::is_node_type(&node.node_type) {
                problems.push(Problem::UnknownType {
                    node: node.name.clone(),
                    node_type: node.node_type.clone(),
                });
            }
        }
        for (name, count) in &seen {
            if *count > 1 {
                problems.push(Problem::DuplicateNode {
                    name: (*name).to_string(),
                });
            }
        }
        problems.extend(self.parts_problems());

        let mut groups: BTreeMap<&str, usize> = BTreeMap::new();
        for group in &self.groups {
            *groups.entry(group.name.as_str()).or_insert(0) += 1;
            if let Err(why) = group.polling_interval() {
                problems.push(Problem::BadInterval {
                    group: group.name.clone(),
                    why,
                });
            }
        }
        for (name, count) in &groups {
            if *count > 1 {
                problems.push(Problem::DuplicateGroup {
                    name: (*name).to_string(),
                });
            }
        }

        // A declared group must hold something.
        for group in &self.groups {
            if !self
                .nodes
                .iter()
                .any(|node| node.group.as_deref() == Some(group.name.as_str()))
            {
                problems.push(Problem::EmptyGroup {
                    group: group.name.clone(),
                });
            }
        }

        // A node's group must exist, and the group owns the interval.
        for node in &self.nodes {
            let Some(group) = &node.group else { continue };
            if self.group(group).is_none() {
                problems.push(Problem::NoSuchGroup {
                    node: node.name.clone(),
                    group: group.clone(),
                });
            }
            for rate in ["interval", "polling_interval"] {
                if node.attributes.contains_key(rate) {
                    problems.push(Problem::IntervalInAGroup {
                        node: node.name.clone(),
                        group: group.clone(),
                        attribute: rate,
                    });
                }
            }
        }

        // How often a node is polled, whether it is asked, having a trigger,
        // or simply read; and how long an asked one takes to answer, which
        // means nothing without a trigger.
        for node in &self.nodes {
            let said = |name: &str| node.attributes.contains_key(name);
            let asked = said("trigger");

            // The rate is a length of time, read as every interval is: one
            // that does not read would otherwise be taken as no rate at all,
            // and the node never polled.
            if let Some(Err(why)) = node
                .attributes
                .get("polling_interval")
                .map(|value| crate::graph::parse_interval(value.as_str()))
            {
                problems.push(Problem::BadNode {
                    node: node.name.clone(),
                    why: format!(
                        "\"{}\": polling_interval: {why}; write a length of \
                         time as a number, a space and a unit, such as 100 ms",
                        node.name
                    ),
                });
            }

            // The names it had when there were two of it, said by name
            // rather than as words nothing reads.
            for old in ["poll_interval", "trigger_interval"] {
                if said(old) {
                    problems.push(Problem::BadNode {
                        node: node.name.clone(),
                        why: format!(
                            "\"{}\": {old} is polling_interval now: rename it",
                            node.name
                        ),
                    });
                }
            }

            if said("read_delay") && !asked {
                problems.push(Problem::ReadDelayWithoutTrigger {
                    node: node.name.clone(),
                });
            }
            // What has to be polled says how often, unless nothing is read
            // from it. Not said of one that gives the rate by an old name,
            // which is told the new one.
            if node.group.is_none()
                && !["polling_interval", "poll_interval", "trigger_interval"]
                    .into_iter()
                    .any(said)
                && self.links.iter().any(|link| {
                    link.from.split('.').next().unwrap_or(&link.from)
                        == node.name
                })
            {
                if let Some(why) = polled(node) {
                    problems.push(Problem::NoPollingInterval {
                        node: node.name.clone(),
                        why,
                    });
                }
            }
            // And a part that sends, not being asked, has no rate to state.
            if said("polling_interval")
                && !asked
                && node.is_device()
                && crate::graph::interface::node_sends(node)
            {
                problems.push(Problem::RateOnASender {
                    node: node.name.clone(),
                    node_type: node.node_type.clone(),
                });
            }
        }

        // An init is written as the node opens, so it needs somewhere to go
        // then: a datagram device that speaks first has not said where it is
        // yet.
        for node in self.nodes.iter().filter(|node| {
            node.is_device()
                && node.node_type == "network"
                && node.attributes.contains_key("init")
        }) {
            let protocol = node
                .attributes
                .get("protocol")
                .map(|p| p.as_str().to_string())
                .unwrap_or_default();
            if !matches!(protocol.as_str(), "udp" | "unix_dgram") {
                continue;
            }
            let read = self.links.iter().any(|link| {
                link.from.split('.').next().unwrap_or(&link.from) == node.name
            });
            let asked = node.attributes.contains_key("trigger");
            if crate::graph::interface::speaks_first(read, asked) {
                problems.push(Problem::InitBeforeItSpeaks {
                    node: node.name.clone(),
                    protocol,
                });
            }
        }

        // And where a device sends from is said of one that speaks first,
        // and of no other: see `Problem::SendsFromSpokenTo`. Whether the
        // node is a datagram one is `reach`'s to say, and said there.
        for node in self.nodes.iter().filter(|node| {
            node.is_device() && node.attributes.contains_key("sends_from")
        }) {
            let read = self.links.iter().any(|link| {
                link.from.split('.').next().unwrap_or(&link.from) == node.name
            });
            let asked = node.attributes.contains_key("trigger");
            // A device with no line at all is neither, and is reported as
            // one with nothing joined to it: said here, it would be called
            // driven for want of being read.
            let driven = !self.sources_of(&node.name).is_empty();
            if !read && !asked && !driven {
                continue;
            }
            if !crate::graph::interface::speaks_first(read, asked) {
                problems.push(Problem::SendsFromSpokenTo {
                    node: node.name.clone(),
                    asked,
                });
            }
        }

        // Links: both ends must be nodes, each end must be a terminal that
        // node has, the two ends must carry the same stream, and no sink
        // twice.
        let mut bound: BTreeMap<(String, String), usize> = BTreeMap::new();
        // Every link, as the pair of ends it joins: a link written twice is
        // two deliveries of every datum, and two lines in the drawing lying on
        // top of each other.
        let mut drawn: BTreeSet<(String, String)> = BTreeSet::new();
        // Which nodes have a link on a sink and which on a source, for the
        // rule below that a device and the ground need one or the other.
        let mut linked: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
        for link in &self.links {
            let described = |to: &str| format!("\"{}\" to \"{to}\"", link.from);
            let origin = link.origin();

            let leaves = match self.node(&origin.node) {
                None => {
                    problems.push(Problem::NoSuchNode {
                        from: origin.node.clone(),
                        link: described(&link.to.each().join(", ")),
                        missing: origin.node.clone(),
                    });
                    continue;
                }
                Some(node) => {
                    linked.entry(node.name.as_str()).or_default().1 = true;
                    // Which of its data sources this link leaves by, and what
                    // stream that carries.
                    match terminals::terminal_at(
                        &node.node_type,
                        terminals::function_of(node),
                        origin.input.as_deref(),
                        false,
                    ) {
                        Ok(terminal) => terminal,
                        Err(why) => {
                            problems.push(Problem::BadTerminal {
                                from: origin.node.clone(),
                                link: described(&link.to.each().join(", ")),
                                why,
                            });
                            continue;
                        }
                    }
                }
            };

            for destination in link.to.each() {
                if !drawn.insert((link.from.clone(), destination.to_string())) {
                    problems.push(Problem::DuplicateLink {
                        from: origin.node.clone(),
                        to: destination.to_string(),
                    });
                    continue;
                }
                let Destination { node, input } =
                    Destination::parse(destination);
                if node == origin.node {
                    problems.push(Problem::SelfLink { node });
                    continue;
                }
                let arrives = match self.node(&node) {
                    None => {
                        problems.push(Problem::NoSuchNode {
                            from: origin.node.clone(),
                            link: described(destination),
                            missing: node,
                        });
                        continue;
                    }
                    Some(at) => {
                        linked.entry(at.name.as_str()).or_default().0 = true;
                        match terminals::terminal_at(
                            &at.node_type,
                            terminals::function_of(at),
                            input.as_deref(),
                            true,
                        ) {
                            // Carried with the terminal: whether this one is
                            // held to a single source, which is the node
                            // type's business and not the link's.
                            Ok(terminal) => terminal.map(|terminal| {
                                (terminal, terminals::merges(&at.node_type))
                            }),
                            Err(why) => {
                                problems.push(Problem::BadTerminal {
                                    from: origin.node.clone(),
                                    link: described(destination),
                                    why,
                                });
                                continue;
                            }
                        }
                    }
                };

                // The same stream at both ends. A link from a source carrying
                // the readings into a sink that takes commands is a link drawn
                // backwards, and it would be found at run time as a device
                // that answers nothing.
                if let (Some(leaves), Some((arrives, _))) = (&leaves, &arrives)
                {
                    match (
                        terminals::stream_of(leaves),
                        terminals::stream_of(arrives),
                    ) {
                        (Some((_, one)), Some((_, two))) if one != two => {
                            problems.push(Problem::CrossedStreams {
                                from: origin.node.clone(),
                                link: described(destination),
                                leaves: leaves.clone(),
                                arrives: arrives.clone(),
                            });
                            continue;
                        }
                        _ => {}
                    }
                }

                // A sink takes one source: two into one would be two streams
                // interleaved, and nothing downstream could tell them apart.
                // Except the ground's, which can: every device's telemetry
                // arrives at the ground labelled with the device's id, so
                // one gateway node is where the whole vehicle reports. See
                // `terminals::Terminals::merges`.
                if let Some((arrives, merges)) = arrives {
                    if !merges {
                        *bound.entry((node, arrives)).or_insert(0) += 1;
                    }
                }
            }
        }
        for ((node, input), count) in bound {
            if count > 1 {
                problems.push(Problem::InputBoundTwice { node, input });
            }
        }

        problems.extend(self.exports_problems());

        // A device and the ground link have to be joined to something.
        //
        // A device with neither a sink nor a source linked is a device the
        // configuration describes and nothing reads or drives -- a sensor
        // nobody looks at, which is a line somebody meant to connect. The
        // ground link is the same the other way about: one with nothing on it
        // receives no telemetry and sends no commands.
        //
        // Either will do. A device that is only read has a source and no
        // sink; one that is only driven -- a heater, a valve, a latch -- has a
        // sink and no source; and both are configurations somebody means.
        //
        // And a device whose telemetry goes to the ground is joined to the
        // ground, by a link the `tcspecial` section describes rather than one
        // drawn: see `crate::graph::telemetry`. A section that does not read
        // is complained about where the section is checked, and leaves every
        // device judged by its drawn links alone.
        let telemetered: BTreeSet<String> = crate::graph::telemetry::of(self)
            .map(|links| {
                links
                    .into_iter()
                    .filter(|l| {
                        l.via == crate::graph::telemetry::Via::DeviceTelemetry
                    })
                    .map(|l| l.source)
                    .collect()
            })
            .unwrap_or_default();
        for node in self
            .nodes
            .iter()
            .filter(|node| {
                node.is_device() || crate::gateway::is_gateway(&node.node_type)
            })
            .filter(|node| !telemetered.contains(&node.name))
        {
            let (sink, source) =
                linked.get(node.name.as_str()).copied().unwrap_or_default();
            if !sink && !source {
                problems.push(Problem::NodeOnNoLink {
                    node: node.name.clone(),
                    node_type: node.node_type.clone(),
                });
            }
        }

        // A node nobody reaches and nobody reads.
        let mut touched: BTreeSet<&str> = BTreeSet::new();
        for link in &self.links {
            // The borrow has to outlive the loop, so the node is found in the
            // graph rather than parsed into a String here.
            let name = link.from.split('.').next().unwrap_or(&link.from);
            if let Some(node) = self.node(name) {
                touched.insert(node.name.as_str());
            }
            for destination in link.to.each() {
                // The borrow has to outlive the loop, so the node name is
                // found in the graph rather than parsed into a String here.
                let name = destination.split('.').next().unwrap_or(destination);
                if let Some(node) = self.node(name) {
                    touched.insert(node.name.as_str());
                }
            }
        }
        // A command binding touches both ends of itself. A gateway link exists
        // to carry commands as much as to carry telemetry, and a thermostat
        // whose setpoint is the only thing the ground sets is reached by the
        // binding and by nothing else -- so a configuration judged by its links
        // alone would call both of them unconnected and refuse something
        // correct.
        for binding in &self.commands {
            if let Some(node) = self.node(&binding.from) {
                touched.insert(node.name.as_str());
            }
            let target = binding.target();
            if let Some(node) = self.node(&target.node) {
                touched.insert(node.name.as_str());
            }
        }

        // A device reporting to the ground is reached by its telemetry link,
        // as above.
        for name in &telemetered {
            if let Some(node) = self.node(name) {
                touched.insert(node.name.as_str());
            }
        }

        // Except a node whose every terminal is meant to be left unlinked,
        // marked so or always so -- a rectangular wave set up and not yet
        // wired to anything -- which says that nothing linked is what was
        // meant.
        let all_optional = |node: &Node| {
            terminals::terminals_for(
                &node.node_type,
                terminals::function_of(node),
            )
            .is_some_and(|has| {
                has.sinks
                    .iter()
                    .chain(has.sources)
                    .all(|terminal| terminals::is_optional(node, terminal))
            })
        };
        for node in &self.nodes {
            if !node.name.trim().is_empty()
                && !touched.contains(node.name.as_str())
                && !all_optional(node)
            {
                problems.push(Problem::Unconnected {
                    node: node.name.clone(),
                });
            }
        }

        // Every terminal linked, or marked as meant to be left unused; and
        // every mark one that marks something.
        for node in &self.nodes {
            for why in terminals::mark_problems(node) {
                problems.push(Problem::BadNode {
                    node: node.name.clone(),
                    why,
                });
            }
        }
        for unlinked in self.unlinked_terminals() {
            if !unlinked.optional {
                problems.push(Problem::UnlinkedTerminal {
                    node: unlinked.node,
                    terminal: unlinked.terminal.to_string(),
                });
            }
        }

        // Every link to the ground has a port of its own that exists: a base
        // at 65500 and sixty nodes counted from it is a configuration that
        // reads and sockets that cannot be, and two sources on one port would
        // arrive interleaved. A section that does not read is complained
        // about where the section is checked, and not again here -- asked of
        // the section itself rather than of what has been complained about so
        // far, because that check comes later and the two would otherwise both
        // say it.
        if let Err(refused) = crate::graph::telemetry::of(self) {
            match refused.node {
                Some(node) => problems.push(Problem::Clash {
                    node,
                    why: refused.why,
                }),
                None if self.tcspecial_reads() => {
                    problems.push(Problem::BadTcspecial { why: refused.why })
                }
                None => {}
            }
        }

        // On a software bus: every message ID inside the allotment, of the
        // type its use needs and used once, and every source's largest datum
        // small enough for the bus to carry. Asked only where the section
        // reads, which is complained about where it is checked.
        if self.tcspecial_reads() {
            if let Err(refused) = crate::graph::telemetry::msgids(self) {
                match refused.node {
                    Some(node) => problems.push(Problem::Clash {
                        node,
                        why: refused.why,
                    }),
                    None => problems
                        .push(Problem::BadTcspecial { why: refused.why }),
                }
            }
            for (node, why) in self.too_large_for_the_bus() {
                problems.push(match node {
                    Some(node) => Problem::BadNode { node, why },
                    None => Problem::BadTcspecial { why },
                });
            }

            // Under Yamcs: every APID used once, so the ground can sort
            // what arrives into its streams. Asked only where the section
            // reads, as the message IDs are.
            if let Err(refused) = crate::graph::telemetry::apids(self) {
                match refused.node {
                    Some(node) => problems.push(Problem::Clash {
                        node,
                        why: refused.why,
                    }),
                    None => problems
                        .push(Problem::BadTcspecial { why: refused.why }),
                }
            }
        }

        // Every F´ bridge's model can be made: each source drawn into a
        // gateway_fprime node named as F´ can name its channel, and no ID
        // past 32 bits or shared with another bridge's. Refused here, as the
        // file is read, because the model is made from the file on the
        // ground and a model that could not be made is a bridge that could
        // not be built. See `crate::graph::fprime`.
        if let Err(refused) = crate::graph::fprime::every(self) {
            problems.push(Problem::Clash {
                node: refused.node,
                why: refused.why,
            });
        }

        // A usb node's terminals are a device's, and which of them carries
        // anything is which USB endpoints it gives: a line out of one that
        // reads no IN endpoint would carry nothing, and a line into one with
        // no OUT endpoint would have nowhere to go.
        for node in self.nodes.iter().filter(|n| n.node_type == "usb") {
            let given =
                |attribute: &str| node.attributes.contains_key(attribute);
            let leaves =
                self.links.iter().any(|l| l.origin().node == node.name);
            let arrives = self.links.iter().any(|l| {
                l.to.each()
                    .into_iter()
                    .any(|to| Destination::parse(to).node == node.name)
            });
            for (linked, attribute, line, direction) in [
                (leaves, "in_endpoint", "leaves it", "read from"),
                (arrives, "out_endpoint", "reaches it", "sent to"),
            ] {
                if linked && !given(attribute) {
                    problems.push(Problem::BadNode {
                        node: node.name.clone(),
                        why: format!(
                            "\"{}\": a line {line}, and it gives no \
                             {attribute}, the USB endpoint that line's data \
                             would be {direction}: give {attribute}, or take \
                             the line out",
                            node.name
                        ),
                    });
                }
            }
        }

        // A ground link that receives -- commands, or a line out of it --
        // says where aboard the ground sends them: both its address and its
        // port. One that only sends to its ground_base binds nothing.
        for node in self
            .nodes
            .iter()
            .filter(|n| crate::gateway::is_gateway(&n.node_type))
        {
            let commanded = self.commands.iter().any(|b| b.from == node.name);
            let feeds = self.links.iter().any(|l| l.origin().node == node.name);
            // On a software bus, what it receives is published under its
            // cmd_msgid, as a socket's arrives at its address and port.
            if crate::graph::reach::on_bus(node) {
                if (commanded || feeds)
                    && !node.attributes.contains_key("cmd_msgid")
                {
                    problems.push(Problem::BadNode {
                        node: node.name.clone(),
                        why: format!(
                            "\"{}\" receives from the cFS software bus -- {} \
                             -- so it needs the message ID that is published \
                             under: say cmd_msgid",
                            node.name,
                            if commanded {
                                "a command binding comes from it"
                            } else {
                                "a line leaves it"
                            }
                        ),
                    });
                }
                continue;
            }
            if (commanded || feeds) && !crate::graph::reach::binds(node) {
                problems.push(Problem::BadNode {
                    node: node.name.clone(),
                    why: format!(
                        "\"{}\" receives from the ground -- {} -- so it needs \
                         an address and port for the ground to send to: say \
                         address and port",
                        node.name,
                        if commanded {
                            "a command binding comes from it"
                        } else {
                            "a line leaves it"
                        }
                    ),
                });
            }
        }

        // Command bindings: from the ground, to an attribute of a real node,
        // and each once.
        let mut bound: BTreeSet<(&str, &str)> = BTreeSet::new();
        for binding in &self.commands {
            if !bound.insert((&binding.from, &binding.sets)) {
                problems.push(Problem::BindingTwice {
                    from: binding.from.clone(),
                    sets: binding.sets.clone(),
                });
            }
            match self.node(&binding.from) {
                Some(node) if crate::gateway::is_gateway(&node.node_type) => {}
                _ => problems.push(Problem::NotAGatewayLink {
                    from: binding.from.clone(),
                }),
            }

            let target = binding.target();
            if target.input.is_none() {
                problems.push(Problem::NoAttributeNamed {
                    sets: binding.sets.clone(),
                });
                continue;
            }
            if self.node(&target.node).is_none() {
                problems.push(Problem::NoSuchTarget {
                    sets: binding.sets.clone(),
                });
            }
            if target.input.as_deref().is_some_and(|attribute| {
                crate::Attribute::of(attribute).is_err()
            }) {
                problems.push(Problem::AttributeTooLong {
                    sets: binding.sets.clone(),
                });
            }
        }

        // The computations: what each says it computes, and what that
        // computation must be told. Checked here so that a thermostat with no
        // band or a program with no deadline is a fault found on a desk --
        // these rules used to live in the flight software, where this tool
        // could not reach them.
        for node in self.nodes.iter().filter(|n| n.node_type == "compute") {
            let what = match crate::node::vehicle::compute::params_of(
                &node.name,
                &node.attributes,
            ) {
                Ok(what) => what,
                Err(why) => {
                    problems.push(Problem::BadCompute {
                        node: node.name.clone(),
                        why,
                    });
                    continue;
                }
            };

            // A vote says which inputs it is over, and the links say which
            // arrive. Both are checked, and against each other: a vote over
            // three sensors whose third link was deleted has two inputs, each
            // bound exactly once, and would otherwise quietly become a vote
            // over two -- which is no vote at all, two readings that disagree
            // having no majority between them.
            if let crate::node::vehicle::compute::Computation::Vote(vote) =
                &what
            {
                let mut bound = self.inputs_bound_at(&node.name);
                let mut declared = vote.inputs.clone();
                bound.sort();
                declared.sort();
                if bound != declared {
                    problems.push(Problem::VoteInputs {
                        node: node.name.clone(),
                        declared,
                        bound,
                    });
                }
            }
            if let crate::node::vehicle::compute::Computation::Consolidator(
                consolidator,
            ) = &what
            {
                for why in self.consolidator_problems(&node.name, consolidator)
                {
                    problems.push(Problem::BadCompute {
                        node: node.name.clone(),
                        why,
                    });
                }
            }
        }

        // What units the values reaching each computation are in: one unit,
        // and values at all, and a thermostat's band in that unit's range.
        // See `units`, which says what unit every node sends.
        for (node, why) in super::units::problems(self) {
            problems.push(Problem::BadCompute { node, why });
        }

        // What each terminal carries, and whether the two ends of each link
        // carry the same type: see `link_types`, and "Typed links" in the
        // design.
        for (node, why) in super::link_types::problems(self) {
            problems.push(Problem::BadNode { node, why });
        }
        let most = super::largest::most_datum(self);
        for (node, attribute, said) in super::link_types::unbounded(self) {
            problems.push(Problem::Unbounded {
                node,
                attribute,
                said,
                most,
            });
        }
        for node in super::largest::unbounded_senders(self) {
            problems.push(Problem::Unsized { node, most });
        }
        for (node, bytes) in super::largest::too_large(self) {
            problems.push(Problem::TooLarge { node, bytes, most });
        }

        // What each command binding sets, which the node it names must take
        // from the ground, as a type: see `settings`.
        for (node, why) in super::settings::problems(self) {
            problems.push(Problem::BadNode { node, why });
        }

        // A `null-` node, a `tee-` node and a `ping` node say nothing about
        // themselves.
        //
        // They have nothing to say: none is opened, none has parameters, and
        // what each does is fixed -- a null node drops what arrives, a tee
        // sends it on both ways, and a ping node answers each ping with the
        // time (see `crate::node::vehicle::ping`). So an attribute on one is a
        // word nothing reads -- most likely a node whose type was changed and
        // whose attributes were left behind -- and it is refused by name rather
        // than ignored, which is the rule every other type is held to.
        for node in self.nodes.iter() {
            let does = match node.node_type.as_str() {
                "null-gateway" => "drops what the ground sends it",
                "null-device" => "drops the device data it is sent",
                "tee-gateway" => {
                    "sends what the ground sends it on as gateway data and \
                     again as device data"
                }
                "tee-device" => {
                    "sends the device data it is sent on as device data and \
                     again as gateway data"
                }
                "ping" => {
                    "answers each ping from the ground with the vehicle's time"
                }
                _ => continue,
            };
            for attribute in node.attributes.keys() {
                // A tee states the type it passes on, which is the one thing
                // it has to be told: see `link_types`.
                if attribute == "carries" && node.node_type.starts_with("tee-")
                {
                    continue;
                }
                // And any of them may mark a terminal optional, which is
                // judged where the terminals are.
                if terminals::is_optional_mark(attribute) {
                    continue;
                }
                problems.push(Problem::BadNode {
                    node: node.name.clone(),
                    why: format!(
                        "\"{}\": \"{attribute}\" is not an attribute of a {} \
                         node: a {} node {does} and has nothing to be told, so \
                         take the attribute out",
                        node.name, node.node_type, node.node_type
                    ),
                });
            }
        }

        // The framing nodes: what each says of its frames, and whether the
        // line of each device whose frames reach it splits its reads where
        // the frames end. Checked here because a node handed half a frame,
        // or two, refuses every one of them: on a desk that is a
        // configuration to correct, and in flight it is a device lost.
        for node in self
            .nodes
            .iter()
            .filter(|n| crate::node::vehicle::is_framing(&n.node_type))
        {
            if let Err(why) = self.framing_problem(node) {
                problems.push(Problem::BadNode {
                    node: node.name.clone(),
                    why,
                });
            }
        }

        // The apps: each is the program it names, and what else it may be told
        // is `node::app`'s to say -- one rule for all five kinds, the three
        // that are the vehicle's own and the two that are devices. Checked
        // here for the reason a computation's parameters are: a program nobody
        // named is a node the vehicle cannot start, and a desk is where that is
        // worth finding out.
        for node in self
            .nodes
            .iter()
            .filter(|n| crate::node::app::Kind::of(&n.node_type).is_some())
        {
            if let Err(why) = crate::node::app::params_of(
                &node.name,
                &node.node_type,
                &node.attributes,
            ) {
                problems.push(Problem::BadNode {
                    node: node.name.clone(),
                    why,
                });
            }
        }

        // The logs, and whether what links into each of them fits the shape it
        // writes. Settled here and not when a record is written: a log that
        // would have to refuse a record in flight loses telemetry at the
        // moment telemetry is worth most.
        for node in self.nodes.iter().filter(|n| n.node_type == "log") {
            if let Err(why) = crate::node::vehicle::log::name_fits(&node.name) {
                problems.push(Problem::LogNameTooLong {
                    node: node.name.clone(),
                    why,
                });
                continue;
            }
            let params = match crate::node::vehicle::log::params_of(
                &node.name,
                &node.attributes,
            ) {
                Ok(params) => params,
                Err(why) => {
                    problems.push(Problem::BadLog {
                        node: node.name.clone(),
                        // The name is in the problem already; the reason need
                        // not carry it twice.
                        why: why
                            .strip_prefix(&format!("\"{}\": ", node.name))
                            .unwrap_or(&why)
                            .to_string(),
                    });
                    continue;
                }
            };

            // Only a fixed-length log is particular: the two variable formats
            // take a record of any length, so any source suits them.
            let Some(wanted) = params.format.exactly() else {
                continue;
            };

            for source in self.sources_of(&node.name) {
                let produces = self.record_bytes_of(source);
                if produces != Some(wanted) {
                    problems.push(Problem::LogSourceMismatch {
                        log: node.name.clone(),
                        source: source.to_string(),
                        wanted,
                        produces,
                    });
                }
            }
        }

        // What tcspecial itself is configured with.
        //
        // Required: a graph describes what the vehicle carries and what is
        // done with it, and none of that reaches the ground unless something
        // says where commands are taken and where beacons go. Checked with
        // the same code the device sets are checked with, so that one
        // mistake is one complaint wherever the section is written.
        match &self.tcspecial {
            None => problems.push(Problem::NoTcspecial),
            Some(said) => match section_refusal(said) {
                Err(why) => problems.push(Problem::BadTcspecial { why }),
                // Every gateway node is of the kind the section answers to.
                // A vehicle answers to one: commands, beacons and data all go
                // the one way, so that an operator never has to ask which of
                // two masters a command came from.
                Ok(kind) => {
                    for node in self.nodes.iter() {
                        if let Some(why) = gateway_stray(kind, &node.node_type)
                        {
                            problems.push(Problem::BadNode {
                                node: node.name.clone(),
                                why,
                            });
                        }
                    }
                }
            },
        }

        // Every node that is opened says what opening it takes.
        //
        // The rules are the ones that have been tested against real buses,
        // reached rather than restated: a bus and an address for a device on
        // one, a protocol and an address and a port for a network link, a
        // path and a set of lines for discrete lines. What this moves is a
        // whole class of error from flight time to desk time -- a sensor with
        // no address used to be found when the vehicle tried to open it.
        //
        // Only the nodes that are reached over an interface. A computation and
        // a log have their own rules below, and a node whose type nothing
        // recognises is refused by name already -- a second complaint about
        // its attributes would bury the one that says what is actually wrong.
        //
        // An app node is not reached over an interface at all, and two of them
        // are devices: a device that is a program is reached by running it,
        // which is why it names a program and no bus. Asking this of one would
        // refuse every `app_dev` in every file for want of an address it has no
        // use for.
        for node in self.nodes.iter().filter(|node| is_opened(node)) {
            if let Err(why) = crate::graph::reach::reach_of(node) {
                problems.push(Problem::BadNode {
                    node: node.name.clone(),
                    why,
                });
            }
        }

        // Two nodes that want one thing. Run over every node that is
        // opened, in the order the configuration declares them, so that the
        // claim which came first is the one that stands.
        let mut taken: BTreeMap<Claim, String> = BTreeMap::new();
        for node in self.nodes.iter().filter(|node| is_opened(node)) {
            // A node whose terms will not parse has no claim to compare: the
            // rule above names what is wrong with it, and a second complaint
            // built on half-read terms would bury that one.
            let Ok(reach) = crate::graph::reach::reach_of(node) else {
                continue;
            };
            for (claim, what) in claims_of(&node.name, &reach.endpoint) {
                match taken.get(&claim) {
                    Some(first) => {
                        problems.push(Problem::TwoNodesWantOneThing {
                            node: node.name.clone(),
                            message: format!(
                            "{first} and {what} both want {}: neither could be \
                             opened beside the other",
                            claim_text(&claim)
                        ),
                        })
                    }
                    None => {
                        taken.insert(claim, what);
                    }
                }
            }
        }

        // And no two sockets of any other kinds are one: the section's
        // links, each source's link to the ground, each node's address and
        // each sim_address. The pairs above, and two sources on one port of
        // the ground, are held apart by their own rules and not again here.
        // See `crate::graph::sockets`.
        for clash in crate::graph::sockets::clashes(self) {
            problems.push(match clash.node {
                Some(node) => Problem::TwoNodesWantOneThing {
                    node,
                    message: clash.why,
                },
                None => Problem::BadTcspecial { why: clash.why },
            });
        }

        // What may be written to a device.
        //
        // A device that is read is asked for its readings, and the bytes
        // that ask are its trigger -- so a device that is read, is written
        // to, and states no trigger is a configuration delivering data to
        // something it also describes as answering nothing. The usual cause
        // is a link drawn to the wrong node.
        //
        // Only a device that is read. A device that is written and never
        // read -- a heater, a valve, a latch -- is driven rather than asked,
        // and there is nothing for a trigger to do on one: the bytes would be
        // written before a read that never happens. Requiring one there would
        // be requiring an attribute that means nothing, which is how a rule
        // gets worked around rather than obeyed.
        //
        // And not of a device that is a program. What asks an `app_all_dev`
        // for a reading is the gateway data arriving on its interface -- that
        // being the whole of what its program is given -- so the bytes that
        // ask are the datum itself and there is no trigger to state. An
        // `app_dev` is asked nothing at all and has no sink for a link to
        // arrive at, so nothing reaches this rule by that road either.
        //
        // Nor of a set of discrete lines, which cannot be triggered at all.
        // What arrives at one is what its lines are driven to, or a request
        // for a report of what they are, and each is asked for by being what
        // it is: a gpio_inout is driven and read, and a gpio_in asked at its
        // world-in is read, and neither has a trigger to state.
        for node in self
            .nodes
            .iter()
            .filter(|n| n.is_device() && asked_by_a_trigger(&n.node_type))
        {
            if node.attributes.contains_key("trigger") {
                continue;
            }
            // Whatever terminal it leaves by: a device read through its
            // `world-out` is a device that is read.
            let read = self.links.iter().any(|link| {
                link.from.split('.').next().unwrap_or(&link.from) == node.name
            });
            if !read {
                continue;
            }
            for from in self.sources_of(&node.name) {
                problems.push(Problem::UntriggeredInput {
                    node: node.name.clone(),
                    from: from.to_string(),
                });
            }
        }

        problems
    }

    /// What is wrong with a consolidator's place in the graph, which its
    /// node alone cannot say: its inputs and the links that bind them, how
    /// many there are, where its datum goes, and what asks it for one. See
    /// "Compute elements" in the design.
    ///
    /// # Arguments
    ///
    /// * `node`         - The consolidator's name.
    /// * `consolidator` - What it says it is.
    ///
    /// # Returns
    ///
    /// Each problem, as a sentence about the node.
    fn consolidator_problems(
        &self,
        node: &str,
        consolidator: &crate::node::vehicle::compute::ConsolidatorParams,
    ) -> Vec<String> {
        let mut problems = Vec::new();

        // Each input linked once, as a vote's is: an input nothing reaches
        // would be none in every datum, which looks like a device that has
        // never spoken.
        let mut bound = self.inputs_bound_at(node);
        let mut declared = consolidator.inputs.clone();
        bound.sort();
        declared.sort();
        if bound != declared {
            problems.push(format!(
                "its world-in lists {declared:?}, and the links bind \
                 {bound:?}: link each input it lists, once, and list each \
                 that is linked"
            ));
        }

        // Its layout, where its inputs are all linked: a default that is not
        // a value of its input's type, or a string or bytes too long to
        // count. An input no link reaches is said just above.
        if bound == declared {
            if let Err(why) = crate::consolidation::Layout::of(
                self,
                node,
                &consolidator.inputs,
                &consolidator.defaults,
            ) {
                problems.push(why);
            }
        }

        // No more inputs than the configuration lets one have. A section
        // that does not read is said where the section is checked.
        if let Some(most) = self.tcspecial.as_ref().and_then(|section| {
            crate::graph::parameters::ci_config_of(
                &crate::graph::parameters::flatten(section),
            )
            .and_then(|json| json.to_ci_config())
            .ok()
            .map(|ci| ci.max_consolidator_inputs)
        }) {
            if consolidator.inputs.len() > most as usize {
                problems.push(format!(
                    "it has {} inputs, and max_consolidator_inputs is {most}: \
                     put the rest in a second consolidator, or raise \
                     max_consolidator_inputs",
                    consolidator.inputs.len()
                ));
            }
        }

        for link in &self.links {
            let origin = link.origin();
            for destination in link.to.each() {
                let Destination { node: to, input } =
                    Destination::parse(destination);

                // What arrives at it other than an input asks for a datum,
                // and is the ground's to send.
                let is_input = input
                    .as_deref()
                    .is_some_and(|name| terminals::stream_of(name).is_none());
                if to == node && !is_input {
                    let from_gateway =
                        self.node(&origin.node).is_some_and(|n| {
                            crate::gateway::is_gateway(&n.node_type)
                        });
                    if !from_gateway {
                        problems.push(format!(
                            "\"{}\" reaches it other than as an input, which \
                             asks it for a datum, and only a gateway may: \
                             link it to an input its world-in lists, or link \
                             a gateway's moc-out to it",
                            link.from
                        ));
                    }
                }

                // What it sends goes to a gateway, a log or a tee: none of
                // them reads it, and anything else would have to take it
                // apart.
                if origin.node == node {
                    let takes = self.node(&to).is_some_and(|n| {
                        crate::gateway::is_gateway(&n.node_type)
                            || n.node_type == "log"
                            || n.node_type.starts_with("tee-")
                    });
                    if !takes {
                        problems.push(format!(
                            "\"{}\" to \"{destination}\": what a consolidator \
                             sends goes to a gateway, a log or a tee, which \
                             take it whole, and to nothing else",
                            link.from
                        ));
                    }
                }
            }
        }
        problems
    }

    /// Every named input of this node that a link binds.
    ///
    /// A terminal is not one of them. `in0` is which *of several* ways into a
    /// computation and a mean is built on knowing; `moc-in` is which *way*
    /// the data is going, and a link may name it on a computation as it does on
    /// any other type. Counting one as an input would make a mean over `in0`
    /// and `in1` look like a mean over three things the moment somebody drew a
    /// line from the ground to it.
    ///
    /// # Arguments
    ///
    /// * `node` - The node's name.
    ///
    /// # Returns
    ///
    /// The inputs links name on it, terminals left out, in the links' order and
    /// once for each link that names one.
    fn inputs_bound_at(&self, node: &str) -> Vec<String> {
        let mut inputs = Vec::new();
        for link in &self.links {
            for destination in link.to.each() {
                let Destination { node: to, input } =
                    Destination::parse(destination);
                if to == node {
                    if let Some(input) = input {
                        if terminals::stream_of(&input).is_none() {
                            inputs.push(input);
                        }
                    }
                }
            }
        }
        inputs
    }

    /// Says what is wrong with a framing node, if anything: what it says
    /// of its frames, and how the lines of the devices sending it frames
    /// split their reads.
    ///
    /// A COBS frame ends in a zero, so a line split by a length prefix, or by
    /// terminators other than that zero alone, splits frames in the wrong
    /// places; so does any terminator for frames that start with their
    /// length, which may hold any byte, and a length prefix that does not
    /// count what theirs counts. A line split by its timeout alone is left
    /// to the device: one that leaves a gap between its frames is split
    /// there.
    ///
    /// # Arguments
    ///
    /// * `node` - The framing node.
    ///
    /// # Returns
    ///
    /// `Ok(())` where nothing is wrong.
    ///
    /// # Errors
    ///
    /// The first thing that is, naming the node and what to change.
    fn framing_problem(&self, node: &super::Node) -> Result<(), String> {
        use crate::node::vehicle::{cobs, length_framed};
        let framing = if node.node_type == cobs::NODE_TYPE {
            cobs::params_of(&node.name, &node.attributes)?;
            None
        } else {
            Some(length_framed::params_of(&node.name, &node.attributes)?)
        };
        for link in &self.links {
            let origin = link.origin();
            if origin.input.as_deref() == Some("moc-out") {
                continue;
            }
            let arrives = link
                .to
                .each()
                .iter()
                .any(|to| super::Destination::parse(to).node == node.name);
            let Some(source) = self.node(&origin.node).filter(|_| arrives)
            else {
                continue;
            };
            let Some(stream) =
                super::reach::reach_of(source).ok().and_then(|r| r.stream)
            else {
                continue;
            };
            let split = match (&framing, stream.length_prefix) {
                (None, Some(prefix)) => Err(format!(
                    "its line splits its reads by a length_prefix of \
                     {prefix}, and a COBS frame ends in a zero: say \
                     terminators: '[00]' in place of length_prefix"
                )),
                (None, None) if stream.terminators.is_empty() => Ok(()),
                (None, None)
                    if stream.terminators == [vec![cobs::DELIMITER]] =>
                {
                    Ok(())
                }
                (None, None) => Err("its line splits its reads at \
                     terminators other than the zero that ends a COBS frame: \
                     say terminators: '[00]' and no other"
                    .to_string()),
                (Some(_), None) if !stream.terminators.is_empty() => Err(
                    "its line splits its reads at terminators, and a frame \
                     that starts with its length may hold any byte: give the \
                     device a length_prefix, or read_timeout alone"
                        .to_string(),
                ),
                (Some(_), None) => Ok(()),
                (Some(framing), Some(prefix)) => framing.split_by(prefix),
            };
            split.map_err(|why| {
                format!(
                    "\"{}\" takes frames from \"{}\", and {why}",
                    node.name, source.name
                )
            })?;
        }
        Ok(())
    }

    /// Every node whose output arrives at this one.
    ///
    /// Each once: a node delivering to two inputs of one destination is one
    /// source of it, and naming it twice would read as two.
    ///
    /// Named as the node, whatever terminal the link left by: a complaint that
    /// said `"n.world-out" produces records of three bytes` would be naming a
    /// thing the file has no entry for.
    ///
    /// # Arguments
    ///
    /// * `node` - The node's name.
    ///
    /// # Returns
    ///
    /// The names of the nodes linked into it, each once, in the links' order.
    fn sources_of(&self, node: &str) -> Vec<&str> {
        let mut sources: Vec<&str> = Vec::new();
        for link in &self.links {
            let arrives = link.to.each().iter().any(|destination| {
                destination.split('.').next().unwrap_or(destination) == node
            });
            let from = link.from.split('.').next().unwrap_or(&link.from);
            if arrives && !sources.contains(&from) {
                sources.push(from);
            }
        }
        sources
    }

    /// How long this node's records are, where the configuration says.
    ///
    /// `read_size` and nothing else. A device read in fixed-size packets says
    /// so and is the case a fixed-length log exists for; a computation's
    /// result is a value of four bytes from one function and a decision of
    /// one byte from another, so its width is a property of the function and
    /// not of the file. It could be read off the function instead, and is
    /// deliberately not: a configuration that fitted a log only because of
    /// what a built-in happens to produce would be made valid or invalid by a
    /// change to tcspecial, which is not something a file can be checked
    /// against. `None` is "not knowable from this configuration", which is
    /// different from a length that disagrees and is reported differently.
    ///
    /// # Arguments
    ///
    /// * `node` - The node's name.
    ///
    /// # Returns
    ///
    /// Its `read_size`; a consolidator's width, which the configuration
    /// does say, from its inputs' types, where every one is of a fixed
    /// width; or `None` for a node not there, any other compute node, a log
    /// node, or one that states no `read_size` or one that is not a number.
    fn record_bytes_of(&self, node: &str) -> Option<u32> {
        let node = self.node(node)?;
        // A consolidator whose every input is of a fixed width sends datums
        // of one width, which its layout says; one with a string or bytes
        // among them does not.
        if let Some(laid) = crate::consolidation::Layout::of_node(self, node) {
            return laid
                .ok()?
                .1
                .fixed_bytes()
                .and_then(|bytes| u32::try_from(bytes).ok());
        }
        if node.node_type == "compute" || node.node_type == "log" {
            return None;
        }
        let stated = node.attributes.get("read_size")?;
        stated.as_str().parse().ok()
    }
}

/// What a node claims that nothing else may claim too.
///
/// What a claim *is* differs by kind, and the difference is what is shared by
/// design. A bus is shared and a place on it is not; a CAN interface is
/// shared and an identifier on it is not; a GPIO chip is shared and a line of
/// it is not. Everything else -- a device file, a socket, a peripheral's node
/// -- is claimed whole.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Claim {
    /// A port on a host. `localhost`, `127.0.0.1` and `::1` are one host, as
    /// they are everywhere else in these rules, so naming it differently does
    /// not make it a different port.
    Port { host: String, port: u16 },
    /// A path in the filesystem: a device, a line, a peripheral, or the file a
    /// Unix socket is named by. One kind of claim for all of them, since what
    /// collides is the path and not what opens it.
    Path(String),
    /// A device on a bus.
    OnBus { bus: String, address: u16 },
    /// A node on a CAN interface, by the identifier its frames carry.
    OnCanBus { interface: String, can_id: u32 },
    /// One line of a GPIO chip.
    OnChip { chip: String, line: u32 },
    /// One IP protocol from one host, on a raw socket. Every raw socket of a
    /// protocol hears every datagram of it, so two nodes reading one protocol
    /// from one host are two nodes each handed the other's data.
    Raw { host: String, protocol: u8 },
}

/// What this node claims, and what to call each claim in a complaint.
///
/// A list because a set of discrete lines claims a line at a time: several
/// nodes commonly watch lines of one chip, and the kernel gives a line to one
/// request at a time, so the chip is not the claim.
///
/// # Arguments
///
/// * `name`     - The node's name.
/// * `endpoint` - What the node opens.
///
/// # Returns
///
/// Each claim, with the quoted node name a complaint calls it by: one for
/// each line of a set of discrete lines, and one for any other endpoint.
pub(crate) fn claims_of(
    name: &str,
    endpoint: &EndpointConfig,
) -> Vec<(Claim, String)> {
    let mut claims = Vec::new();

    let whole = match endpoint {
        EndpointConfig::Network(net) => match net.protocol {
            // A Unix socket is named by a file rather than by a port.
            NetworkProtocol::UnixStream | NetworkProtocol::UnixDgram => {
                Claim::Path(net.address.clone())
            }
            NetworkProtocol::Tcp | NetworkProtocol::Udp => Claim::Port {
                host: crate::types::one_host(&net.address),
                port: net.port,
            },
            NetworkProtocol::Raw(protocol) => Claim::Raw {
                host: crate::types::one_host(&net.address),
                protocol: protocol.number(),
            },
        },
        EndpointConfig::DeviceFile(device) => Claim::Path(device.path.clone()),
        EndpointConfig::Serial(serial) => Claim::Path(serial.path.clone()),
        // The whole interface, not a part of it. A raw HDLC frame carries no
        // address, so there is nothing to tell two nodes on one line apart --
        // which is what makes this a claim on the interface where a CAN
        // node's is a claim on an identifier.
        EndpointConfig::Hdlc(hdlc) => Claim::Path(hdlc.interface.clone()),
        EndpointConfig::Iio(iio) => Claim::Path(iio.path.clone()),
        // One node to an event device, which lists every axis it reads: two
        // would be one stick read twice, each with its own idea of the
        // ranges.
        EndpointConfig::Evdev(evdev) => Claim::Path(evdev.path.clone()),
        // One node to a clock: two would be one clock's readings sent twice.
        EndpointConfig::Phc(phc) => Claim::Path(phc.path.clone()),
        // One node to a camera: a device streams to one reader.
        EndpointConfig::V4l2(v4l2) => Claim::Path(v4l2.path.clone()),
        // One node to a USB device, which reads and writes both its USB
        // endpoints: usbfs gives an interface to one claimant. Named by its
        // IDs and serial number; one without a serial number and one with
        // that could be the same device are not told apart here, and the
        // second to open it is refused when it claims the interface.
        EndpointConfig::Usb(usb) => {
            Claim::Path(format!("usb {}", crate::node::device::usb::named(usb)))
        }
        // One node to a Bluetooth sensor, through one adapter: Linux gives
        // a sensor's ATT channel to one socket, and refuses a second with
        // EBUSY (`l2cap_chan_connect`), whichever characteristic it wants.
        EndpointConfig::Bluetooth(bt) => {
            let address: Vec<String> =
                bt.address.iter().map(|b| format!("{b:02X}")).collect();
            Claim::Path(format!(
                "Bluetooth sensor {} through {}",
                address.join(":"),
                bt.adapter
            ))
        }
        EndpointConfig::Rpmsg(rpmsg) => Claim::Path(rpmsg.path.clone()),
        EndpointConfig::Spi(spi) | EndpointConfig::SpiTmass(spi) => {
            Claim::Path(spi.path.clone())
        }
        EndpointConfig::I2c(i2c) | EndpointConfig::I2cTmass(i2c) => {
            Claim::OnBus {
                bus: i2c.bus.clone(),
                address: i2c.address,
            }
        }
        // A CAN bus is shared by design, like an I2C bus, and what one node
        // takes on it is an identifier: two nodes answering to one identifier
        // on one interface are two nodes reading each other's frames.
        EndpointConfig::Can(can) => Claim::OnCanBus {
            interface: can.interface.clone(),
            can_id: can.can_id,
        },
        // A line at a time, and the chip not at all. Each claim is named by
        // the node alone: which line it is is the claim's own words.
        EndpointConfig::Gpio(gpio) => {
            for line in gpio.lines() {
                claims.push((
                    Claim::OnChip {
                        chip: gpio.path.clone(),
                        line,
                    },
                    format!("\"{name}\""),
                ));
            }
            return claims;
        }
    };

    claims.push((whole, format!("\"{name}\"")));
    claims
}

/// Whether a node is opened over an interface, and so claims what it opens:
/// a device that is not a program, or a gateway. An app node is reached by
/// running it, and names a program and no bus.
///
/// # Arguments
///
/// * `node` - The node.
///
/// # Returns
///
/// Whether it is opened.
pub(crate) fn is_opened(node: &crate::graph::Node) -> bool {
    (node.is_device() && crate::node::app::Kind::of(&node.node_type).is_none())
        || crate::gateway::is_gateway(&node.node_type)
}

/// How a claim reads in a complaint.
///
/// # Arguments
///
/// * `claim` - The claim.
///
/// # Returns
///
/// The thing claimed, as a complaint names it: a host and port, a path, an
/// address on a bus and so on.
pub(crate) fn claim_text(claim: &Claim) -> String {
    match claim {
        Claim::Port { host, port } => format!("{host}:{port}"),
        Claim::Path(path) => path.clone(),
        Claim::OnBus { bus, address } => {
            format!("address {address:#04X} on {bus}")
        }
        Claim::OnCanBus { interface, can_id } => {
            format!("can_id {can_id:#x} on {interface}")
        }
        Claim::OnChip { chip, line } => format!("line {line} on {chip}"),
        Claim::Raw { host, protocol } => {
            format!("IP protocol {protocol} from {host}")
        }
    }
}

/// Why a node has to be polled: nothing tells that it has something to be
/// read. See [`Problem::NoPollingInterval`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Polled {
    /// A device that says nothing until it is read, of this type.
    Quiet(String),
    /// A device that sends, but only in answer to its trigger.
    Asked,
    /// A rectangular wave, whose value is a moment's.
    Wave,
}

/// Says whether a node has to be polled, and why.
///
/// # Arguments
///
/// * `node` - The node.
///
/// # Returns
///
/// Why, or `None` for a node whose data comes of itself, or because
/// something arrived at it.
fn polled(node: &Node) -> Option<Polled> {
    if node.node_type == "compute" {
        use crate::node::vehicle::compute::rectangular_wave::FUNCTION;
        let function = node.attributes.get("function")?;
        return (function.as_str() == FUNCTION).then_some(Polled::Wave);
    }
    if !node.is_device() {
        return None;
    }
    if !crate::graph::interface::node_sends(node) {
        return Some(Polled::Quiet(node.node_type.clone()));
    }
    node.attributes
        .contains_key("trigger")
        .then_some(Polled::Asked)
}

/// Whether a device of this type, read and written, is asked by a trigger,
/// and so must state one: every device but a program, asked by what
/// arrives on its interface, and a set of discrete lines, which is driven by
/// what arrives or asked by it for a report. See the rule in `Graph::check`
/// this is the one statement of, which tcs-cfge marks a drawing by too.
///
/// # Arguments
///
/// * `node_type` - The device's type.
///
/// # Returns
///
/// Whether it is asked by a trigger.
pub fn asked_by_a_trigger(node_type: &str) -> bool {
    crate::node::app::Kind::of(node_type).is_none()
        && crate::node::device::gpio::Kind::of(node_type).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{
        CommandBinding, Destinations, Group, Link, Node, Section,
    };
    use crate::Scalar;
    use std::collections::BTreeMap;

    /// What tcspecial is configured with, for a graph that is otherwise
    /// sound.
    ///
    /// Required of every configuration, so every test that is about something
    /// else has to have one: a graph without it is refused, and a test that
    /// read `check() == []` would be reading the wrong refusal. The values are
    /// the shipped examples'.
    ///
    /// # Returns
    ///
    /// The section's attributes, nested as a file has them.
    fn tcspecial() -> BTreeMap<String, crate::graph::parameters::Parameter> {
        // Written flat and nested here, which is the arrangement everything
        // but the file itself works in: `parameters::nest` is what puts the
        // subsections back.
        crate::graph::parameters::nest(
            &[
                ("gateway", "radio"),
                ("interface", "f15fb48a4356b5fb0a946594c2429773"),
                ("tcs_cmd.recv", "0.0.0.0:4000"),
                ("tcs_cmd.send", "127.0.0.1:4100"),
                ("device_telemetry.source_base", "0.0.0.0:6000"),
                ("device_telemetry.dest_base", "127.0.0.1:6100"),
                ("device_command.source_base", "127.0.0.1:4300"),
                ("device_command.dest_base", "0.0.0.0:4200"),
                ("beacon.default_interval", "5 s"),
                ("beacon.reset_interval", "1 s"),
                ("state_file", "/var/lib/tcspecial/state"),
                ("max_consolidator_inputs", "32"),
                ("beacon.send", "0.0.0.0:5550"),
                ("beacon.recv", "127.0.0.1:5650"),
                ("log.directory", "/var/log/tcspecial"),
                ("log.segment_size", "65536"),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_string(), Scalar::of(value)))
            .collect(),
        )
    }

    /// A gateway node of another kind than the section answers to is
    /// refused, naming both kinds; one of the section's kind, and a node that
    /// is no gateway, are not.
    ///
    /// Asked of the rule directly, because while only the radio is built no
    /// configuration can be read that names another kind for its node to
    /// disagree with.
    #[test]
    fn a_gateway_node_of_another_kind_is_refused() {
        use crate::gateway::GatewayKind;
        let why = gateway_stray(GatewayKind::Cfs, "gateway_radio")
            .expect("a radio under cfs");
        assert!(why.contains("radio") && why.contains("cfs"), "{why}");
        assert_eq!(gateway_stray(GatewayKind::Radio, "gateway_radio"), None);
        assert_eq!(gateway_stray(GatewayKind::Cfs, "log"), None);
    }

    /// A section that names no gateway is refused naming the attribute.
    #[test]
    fn a_section_without_a_gateway_is_refused() {
        let mut said = crate::graph::parameters::flatten(&tcspecial());
        said.remove("gateway");
        let mut g = graph(Vec::new(), Vec::new());
        g.tcspecial = Some(crate::graph::parameters::nest(&said));
        assert!(
            g.check().iter().any(|p| matches!(
                p,
                Problem::BadTcspecial { why } if why.contains("gateway")
            )),
            "{:?}",
            g.check()
        );
    }

    /// A graph built here rather than read, so a test can make one wrong.
    ///
    /// # Arguments
    ///
    /// * `nodes` - Its nodes.
    /// * `links` - Its links.
    ///
    /// # Returns
    ///
    /// The graph, with a sound `tcspecial` section and nothing else.
    fn graph(nodes: Vec<Node>, links: Vec<Link>) -> Graph {
        Graph {
            description: None,
            tcspecial: Some(tcspecial()),
            groups: Vec::new(),
            nodes,
            links,
            commands: Vec::new(),
            files: Vec::new(),
            homes: BTreeMap::new(),
            placed: BTreeMap::new(),
            set_aside: Default::default(),
            named: Default::default(),
            exports: Default::default(),
            includes: Vec::new(),
            parts: Default::default(),
            datasheets: Default::default(),
        }
    }

    /// A string or bytes stated with no most is warned of, by node and
    /// attribute, and does not stop tcspecial; one stated with a most is
    /// not warned of.
    #[test]
    fn an_unbounded_string_or_bytes_is_a_warning_aboard_too() {
        let mut serial = node("modem", "serial");
        serial
            .attributes
            .insert("world-out-type".into(), Scalar::of("bytes"));
        serial
            .attributes
            .insert("moc-in-type".into(), Scalar::of("string(64)"));
        let g = graph(vec![serial], Vec::new());
        let problems = g.check();
        let unbounded: Vec<&Problem> = problems
            .iter()
            .filter(|p| matches!(p, Problem::Unbounded { .. }))
            .collect();
        assert_eq!(unbounded.len(), 1, "{problems:?}");
        let problem = unbounded[0];
        assert_eq!(
            problem,
            &Problem::Unbounded {
                node: "modem".into(),
                attribute: "world-out-type".into(),
                said: "bytes".into(),
                most: crate::graph::largest::most_datum(&g),
            }
        );
        assert_eq!(problem.severity(), Severity::Warning);
        assert!(!problem.refused_aboard());
        assert!(problem.describe().contains("bytes(<most>)"));
        assert!(Problem::NamelessNode.refused_aboard());
    }

    /// Two nodes on one Bluetooth sensor through one adapter claim one
    /// thing, whatever characteristic each wants: the kernel gives the
    /// sensor's ATT channel to one socket. Through another adapter, or on
    /// another sensor, is another claim.
    #[test]
    fn a_bluetooth_node_claims_its_sensor_whole() {
        let sensor = |adapter: &str, last: u8, characteristic: u8| {
            EndpointConfig::Bluetooth(crate::types::BluetoothConfig {
                adapter: adapter.to_string(),
                address: [0xc4, 0x7c, 0x8d, 0x6a, 0x3e, last],
                random: false,
                service: [0; 16],
                characteristic: [characteristic; 16],
                notify: false,
                duplicates: crate::node::device::bluetooth::Duplicates::Refuse,
                read: false,
                write: false,
            })
        };
        let claim =
            |endpoint: &EndpointConfig| claims_of("n", endpoint)[0].0.clone();
        assert_eq!(claim(&sensor("hci0", 1, 1)), claim(&sensor("hci0", 1, 2)));
        assert_ne!(claim(&sensor("hci0", 1, 1)), claim(&sensor("hci1", 1, 1)));
        assert_ne!(claim(&sensor("hci0", 1, 1)), claim(&sensor("hci0", 2, 1)));
        assert_eq!(
            claim_text(&claim(&sensor("hci0", 0x91, 1))),
            "Bluetooth sensor C4:7C:8D:6A:3E:91 through hci0"
        );
    }

    /// A bluetooth node that reads its value is polled, and says how
    /// often; one that takes notifications is heard, and is refused a
    /// rate.
    #[test]
    fn a_bluetooth_node_is_polled_unless_it_is_notified() {
        let problems = |notify: Option<&str>, interval: bool| {
            let mut sensor = node("thermometer", "bluetooth");
            if !interval {
                sensor.attributes.remove("polling_interval");
            }
            if let Some(notify) = notify {
                sensor
                    .attributes
                    .insert("notify".to_string(), Scalar::of(notify));
            }
            let g = graph(
                vec![sensor, node("gateway", "gateway_radio")],
                vec![link("thermometer", &["gateway"])],
            );
            g.check()
        };
        let unpaced = |ps: &[Problem]| {
            ps.iter()
                .any(|p| matches!(p, Problem::NoPollingInterval { .. }))
        };
        let paced = |ps: &[Problem]| {
            ps.iter()
                .any(|p| matches!(p, Problem::RateOnASender { .. }))
        };
        let read = problems(None, false);
        assert!(unpaced(&read), "{read:?}");
        let read = problems(Some("false"), true);
        assert!(!unpaced(&read) && !paced(&read), "{read:?}");
        let notified = problems(Some("true"), true);
        assert!(paced(&notified), "{notified:?}");
        let notified = problems(Some("true"), false);
        assert!(!unpaced(&notified) && !paced(&notified), "{notified:?}");
    }

    /// Two raw nodes reading one protocol from one host claim one thing; a
    /// different protocol, or a different host, is a different claim.
    #[test]
    fn a_raw_node_claims_its_protocol_from_its_host() {
        let raw = |address: &str, number: u8| {
            EndpointConfig::Network(crate::NetworkConfig {
                protocol: NetworkProtocol::Raw(
                    crate::IpProtocol::of(number).expect("a number"),
                ),
                address: address.to_string(),
                port: 0,
            })
        };
        let claim =
            |endpoint: &EndpointConfig| claims_of("n", endpoint)[0].0.clone();
        assert_eq!(
            claim(&raw("localhost", 253)),
            claim(&raw("127.0.0.1", 253))
        );
        assert_ne!(
            claim(&raw("127.0.0.1", 253)),
            claim(&raw("127.0.0.1", 254))
        );
        assert_ne!(claim(&raw("10.0.0.7", 253)), claim(&raw("10.0.0.8", 253)));
        assert_eq!(
            claim_text(&claim(&raw("10.0.0.7", 253))),
            "IP protocol 253 from 10.0.0.7"
        );
    }

    /// A node of this type, with whatever its type cannot do without.
    ///
    /// Every type is given the minimum it is opened with, because a node that
    /// says less than that is refused here now -- and these tests are about
    /// the shape of a graph rather than about which bus anything is on. A
    /// compute node gets a conversion for the same reason, and a conversion
    /// rather than a mean: a mean's inputs are checked against the links,
    /// which is the one computation whose attributes depend on the shape
    /// around it.
    ///
    /// # Arguments
    ///
    /// * `name`      - The node's name.
    /// * `node_type` - Its type, as a configuration spells it.
    ///
    /// # Returns
    ///
    /// The node, in no group.
    fn node(name: &str, node_type: &str) -> Node {
        let mut attributes = BTreeMap::new();
        let minimum: &[(&str, &str)] = match node_type {
            // A sensor sends a whole number, which a conversion takes.
            "i2c" | "i2c_tmass" => &[
                ("path", "/dev/i2c-1"),
                ("address", "0x48"),
                ("world-out-type", "i16"),
                ("polling_interval", "1 s"),
            ],
            "spi" | "spi_tmass" => &[
                ("path", "/dev/spidev0.0"),
                ("max_speed", "1000000"),
                ("spi_mode", "0"),
                ("world-out-type", "i16"),
                ("polling_interval", "1 s"),
            ],
            "serial" => &[
                ("path", "/dev/ttyS0"),
                ("datarate", "9600"),
                ("byte_length", "8"),
                ("stop_bits", "1"),
            ],
            "can" => &[("interface", "can0"), ("can_id", "0x100")],
            "iio" => &[("path", "/dev/iio:device0")],
            "phc" => &[("path", "/dev/ptp0")],
            "usb" => &[
                ("vendor", "0x1209"),
                ("product", "0x0001"),
                ("in_endpoint", "0x81"),
                ("out_endpoint", "0x01"),
                ("read_size", "64"),
            ],
            "bluetooth" => &[
                ("adapter", "hci0"),
                ("address", "C4:7C:8D:6A:3E:91"),
                ("address_type", "public"),
                ("service", "1809"),
                ("characteristic", "2a1c"),
                ("polling_interval", "1 s"),
            ],
            "v4l2" => &[
                ("path", "/dev/video0"),
                ("width", "160"),
                ("height", "120"),
                ("pixel_format", "GREY"),
            ],
            "evdev" => &[
                ("path", "/dev/input/event0"),
                ("axes", "axis=ABS_X minimum=-100 maximum=100"),
            ],
            "rpmsg" => &[("path", "/dev/rpmsg0"), ("service", "telemetry")],
            "gpio_out" => &[("path", "/dev/gpiochip0"), ("lines", "3,4,5")],
            "gpio_in" | "gpio_inout" => &[
                ("path", "/dev/gpiochip0"),
                ("lines", "3,4,5"),
                ("state_interval", "1 s"),
            ],
            "device-file" => {
                &[("path", "/dev/urandom"), ("polling_interval", "1 s")]
            }
            "network" => &[("protocol", "udp"), ("address", "127.0.0.1:5100")],
            "gateway_radio" => &[
                ("address", "10.0.0.1:5000"),
                ("ground_base", "10.0.0.2:5100"),
            ],
            "gateway_fprime" => &[
                ("address", "10.0.0.1:5000"),
                ("bridge_base", "10.0.0.3:7700"),
                ("fprime_id_base", "0x3000"),
            ],
            "gateway_cfs" => &[("cmd_msgid", "0x4281"), ("tlm_base", "0x4240")],
            "gateway_yamcs" => &[
                ("address", "10.0.0.1:5000"),
                ("ground_base", "10.0.0.2:5100"),
                ("apid_base", "0x200"),
            ],
            // An app node is the program it names, and the argument for each
            // stream its kind handles: see `crate::node::app`.
            "app_device_veh" | "app_dev" => {
                &[("executable", "/bin/cat"), ("app-device-arg", "--readings")]
            }
            "app_gateway_veh" => &[
                ("executable", "/bin/cat"),
                ("app-gateway-arg", "--commands"),
            ],
            "app_all_veh" | "app_all_dev" => &[
                ("executable", "/bin/cat"),
                ("app-device-arg", "--readings"),
                ("app-gateway-arg", "--commands"),
            ],
            "compute" => &[
                ("function", "to_kelvin"),
                ("type-in", "i16"),
                ("scale", "1.0"),
                ("offset", "0.0"),
            ],
            _ => &[],
        };
        for (attribute, value) in minimum {
            attributes.insert(attribute.to_string(), Scalar::of(*value));
        }

        Node {
            name: name.to_string(),
            node_type: node_type.to_string(),
            group: None,
            attributes,
        }
    }

    /// A link with no comment.
    ///
    /// # Arguments
    ///
    /// * `from` - What it leaves.
    /// * `to`   - Where it goes.
    ///
    /// # Returns
    ///
    /// The link.
    fn link(from: &str, to: &[&str]) -> Link {
        Link {
            from: from.to_string(),
            to: Destinations::of(to.iter().map(|s| s.to_string()).collect()),
            comment: None,
        }
    }

    /// A usb node is linked only in the directions it has USB endpoints
    /// for: a line out of it needs an in_endpoint, and a line into it an
    /// out_endpoint.
    #[test]
    fn a_usb_node_is_linked_only_where_it_has_a_usb_endpoint() {
        let told = |without: &str| {
            let mut device = node("spectrometer", "usb");
            device.attributes.remove(without);
            if without == "in_endpoint" {
                device.attributes.remove("read_size");
            }
            let g = graph(
                vec![device, node("gateway", "gateway_radio")],
                vec![
                    link("spectrometer", &["gateway"]),
                    link("gateway", &["spectrometer"]),
                ],
            );
            g.check()
                .into_iter()
                .filter_map(|p| match p {
                    Problem::BadNode { node, why }
                        if node == "spectrometer" =>
                    {
                        Some(why)
                    }
                    _ => None,
                })
                .collect::<Vec<String>>()
        };
        assert_eq!(told("nothing"), Vec::<String>::new());
        for without in ["in_endpoint", "out_endpoint"] {
            let said = told(without);
            assert!(
                said.iter()
                    .any(|why| why.contains(&format!("gives no {without}"))),
                "{without}: {said:?}"
            );
        }
    }

    /// A graph that answers to an F´ bridge rather than to the ground.
    ///
    /// # Arguments
    ///
    /// * `nodes` - Its nodes.
    /// * `links` - Its links.
    ///
    /// # Returns
    ///
    /// The graph, its `tcspecial.gateway` being `fprime`.
    fn answering_fprime(nodes: Vec<Node>, links: Vec<Link>) -> Graph {
        let mut said = crate::graph::parameters::flatten(&tcspecial());
        said.insert("gateway".to_string(), Scalar::of("fprime"));
        let mut g = graph(nodes, links);
        g.tcspecial = Some(crate::graph::parameters::nest(&said));
        g
    }

    /// A configuration that answers to an F´ bridge, through a
    /// `gateway_fprime` node, is as sound as one that answers to the ground.
    #[test]
    fn a_graph_answering_to_fprime_is_sound() {
        let g = answering_fprime(
            vec![node("a", "i2c"), node("fsw", "gateway_fprime")],
            vec![link("a", &["fsw"])],
        );
        assert_eq!(besides_terminals(g.check()), Vec::new());
    }

    /// An F´ gateway says where its bridge is and where its IDs begin, and
    /// a node that says it in a radio's words, or a radio that says it in an
    /// F´ gateway's, is told which word is its own.
    #[test]
    fn a_gateway_states_its_far_end_in_its_own_words() {
        let refused = |g: &Graph, node_name: &str, wanted: &str| {
            let problems = g.check();
            assert!(
                problems.iter().any(|p| matches!(
                    p,
                    Problem::BadNode { node, why }
                        if node == node_name && why.contains(wanted)
                )),
                "{node_name} should be told about {wanted}: {problems:?}"
            );
        };

        for missing in ["bridge_base", "fprime_id_base"] {
            let mut fsw = node("fsw", "gateway_fprime");
            fsw.attributes.remove(missing);
            let g = answering_fprime(
                vec![node("a", "i2c"), fsw],
                vec![link("a", &["fsw"])],
            );
            refused(&g, "fsw", missing);
        }

        let mut fsw = node("fsw", "gateway_fprime");
        fsw.attributes
            .insert("ground_base".to_string(), Scalar::of("10.0.0.2:5100"));
        let g = answering_fprime(
            vec![node("a", "i2c"), fsw],
            vec![link("a", &["fsw"])],
        );
        refused(&g, "fsw", "say bridge_base");

        let mut ground = node("ground", "gateway_radio");
        ground
            .attributes
            .insert("fprime_id_base".to_string(), Scalar::of("0x3000"));
        let g =
            graph(vec![node("a", "i2c"), ground], vec![link("a", &["ground"])]);
        refused(&g, "ground", "only a gateway_fprime node");
    }

    /// A graph that answers to Yamcs, its section the radio's with its
    /// APIDs.
    ///
    /// # Arguments
    ///
    /// * `nodes` - Its nodes.
    /// * `links` - Its links.
    ///
    /// # Returns
    ///
    /// The graph, its `tcspecial.gateway` being `yamcs`, its beacon's APID
    /// 0x100, its commands' 0x101 and its device telemetry's counted from
    /// 0x300.
    fn answering_yamcs(nodes: Vec<Node>, links: Vec<Link>) -> Graph {
        let mut said = crate::graph::parameters::flatten(&tcspecial());
        for (name, value) in [
            ("gateway", "yamcs"),
            ("beacon.apid", "0x100"),
            ("tcs_cmd.apid", "0x101"),
            ("device_telemetry.apid_base", "0x300"),
        ] {
            said.insert(name.to_string(), Scalar::of(value));
        }
        let mut g = graph(nodes, links);
        g.tcspecial = Some(crate::graph::parameters::nest(&said));
        g
    }

    /// A configuration that answers to Yamcs through a `gateway_yamcs`
    /// node is sound, and each source's APID is the node's apid_base plus
    /// its node id.
    #[test]
    fn a_graph_answering_to_yamcs_is_sound() {
        let g = answering_yamcs(
            vec![node("a", "i2c"), node("ground", "gateway_yamcs")],
            vec![link("a", &["ground"])],
        );
        assert_eq!(besides_terminals(g.check()), Vec::new());
        let links = crate::graph::telemetry::of(&g).expect("sound");
        assert_eq!(links[0].apid, Some(0x200), "apid_base plus nought");
        let used = crate::graph::telemetry::apids(&g).expect("sound");
        let apids: Vec<u16> = used.iter().map(|u| u.apid).collect();
        assert_eq!(apids, [0x100, 0x101, 0x200, 0x200]);

        // And under the radio a source's link carries no APID.
        let g = graph(
            vec![node("a", "i2c"), node("ground", "gateway_radio")],
            vec![link("a", &["ground"])],
        );
        assert_eq!(crate::graph::telemetry::of(&g).unwrap()[0].apid, None);
        assert_eq!(crate::graph::telemetry::apids(&g), Ok(Vec::new()));
    }

    /// A Yamcs gateway states its apid_base, as an APID, and no other node
    /// does.
    #[test]
    fn a_yamcs_gateway_states_an_apid_base_and_no_other_node_does() {
        let mut ground = node("ground", "gateway_yamcs");
        ground.attributes.remove("apid_base");
        let g = answering_yamcs(
            vec![node("a", "i2c"), ground],
            vec![link("a", &["ground"])],
        );
        assert!(says(&g, Some("ground"), &["say apid_base"]), "{g:?}");

        let mut ground = node("ground", "gateway_yamcs");
        ground
            .attributes
            .insert("apid_base".to_string(), Scalar::of("0x800"));
        let g = answering_yamcs(
            vec![node("a", "i2c"), ground],
            vec![link("a", &["ground"])],
        );
        assert!(says(&g, Some("ground"), &["apid_base", "0x800", "0x7ff"]));

        for (name, node_type) in [("ground", "gateway_radio"), ("a", "i2c")] {
            let mut said = node(name, node_type);
            said.attributes
                .insert("apid_base".to_string(), Scalar::of("0x200"));
            let (other, other_type) = match node_type {
                "i2c" => ("ground", "gateway_radio"),
                _ => ("a", "i2c"),
            };
            let nodes = vec![said, node(other, other_type)];
            let g = graph(nodes, vec![link("a", &["ground"])]);
            assert!(
                says(&g, Some(name), &["only a gateway_yamcs node"]),
                "{name}: {:?}",
                g.check()
            );
        }

        // Nor a radio's configuration a Yamcs node, or the other way about.
        let g = graph(
            vec![node("a", "i2c"), node("ground", "gateway_yamcs")],
            vec![link("a", &["ground"])],
        );
        assert!(says(&g, Some("ground"), &["yamcs", "radio"]));
        let g = answering_yamcs(
            vec![node("a", "i2c"), node("ground", "gateway_radio")],
            vec![link("a", &["ground"])],
        );
        assert!(says(&g, Some("ground"), &["radio", "yamcs"]));
    }

    /// Two uses of one APID are refused, naming both, the APID and what to
    /// change; a downlink past eleven bits is refused; a gateway's own
    /// apid_base and its node id 0's downlink may share one.
    #[test]
    fn apids_that_collide_are_refused() {
        // Under the beacon's.
        let mut ground = node("ground", "gateway_yamcs");
        ground
            .attributes
            .insert("apid_base".to_string(), Scalar::of("0x100"));
        let g = answering_yamcs(
            vec![node("a", "i2c"), ground],
            vec![link("a", &["ground"])],
        );
        assert!(clashes(
            &g,
            "ground",
            &["beacon.apid", "apid_base of \"ground\"", "0x100", "change"]
        ));

        // A downlink under the beacon's: the source at node id 1 -- its
        // name sorts after the gateway's -- counted from 0xFF is 0x100, the
        // beacon's.
        let mut ground = node("ground", "gateway_yamcs");
        ground
            .attributes
            .insert("apid_base".to_string(), Scalar::of("0xFF"));
        let g = answering_yamcs(
            vec![ground, node("s", "i2c")],
            vec![link("s", &["ground"])],
        );
        assert!(clashes(
            &g,
            "ground",
            &["beacon.apid", "sends to \"ground\"", "0x100"]
        ));

        // Two gateways' apid_bases, and one's downlink under the other's.
        let mut second = node("other", "gateway_yamcs");
        second
            .attributes
            .insert("address".into(), Scalar::of("10.0.0.1:5001"));
        second
            .attributes
            .insert("ground_base".into(), Scalar::of("10.0.0.2:6100"));
        let g = answering_yamcs(
            vec![node("a", "i2c"), node("ground", "gateway_yamcs"), second],
            vec![link("a", &["ground", "other"])],
        );
        assert!(clashes(
            &g,
            "other",
            &["apid_base of \"ground\"", "apid_base of \"other\"", "0x200"]
        ));
        let mut second = node("other", "gateway_yamcs");
        second
            .attributes
            .insert("address".into(), Scalar::of("10.0.0.1:5001"));
        second
            .attributes
            .insert("ground_base".into(), Scalar::of("10.0.0.2:6100"));
        second
            .attributes
            .insert("apid_base".into(), Scalar::of("0x202"));
        // The source is node id 2, its name sorting after both gateways'.
        let g = answering_yamcs(
            vec![node("ground", "gateway_yamcs"), node("s", "i2c"), second],
            vec![link("s", &["ground"])],
        );
        assert!(clashes(
            &g,
            "ground",
            &["apid_base of \"other\"", "sends to \"ground\"", "0x202"]
        ));

        // Past eleven bits.
        let mut ground = node("ground", "gateway_yamcs");
        ground
            .attributes
            .insert("apid_base".to_string(), Scalar::of("0x7FF"));
        let g = answering_yamcs(
            vec![ground, node("s", "i2c")],
            vec![link("s", &["ground"])],
        );
        assert!(clashes(&g, "ground", &["apid_base", "0x7ff", "lower"]));

        // A gateway's own apid_base and its node id 0's downlink share
        // one, told apart by the packet type.
        let g = answering_yamcs(
            vec![node("a", "i2c"), node("ground", "gateway_yamcs")],
            vec![link("a", &["ground"])],
        );
        assert_eq!(besides_terminals(g.check()), Vec::new());
    }

    /// Changes one attribute of a graph's `tcspecial` section.
    ///
    /// # Arguments
    ///
    /// * `g`     - The graph.
    /// * `name`  - The attribute's flat name.
    /// * `value` - What it is given.
    ///
    /// # Returns
    ///
    /// The graph, so changed.
    fn with_section(mut g: Graph, name: &str, value: &str) -> Graph {
        let section = g.tcspecial.as_ref().expect("a section");
        let mut said = crate::graph::parameters::flatten(section);
        said.insert(name.to_string(), Scalar::of(value));
        g.tcspecial = Some(crate::graph::parameters::nest(&said));
        g
    }

    /// Under Yamcs, the telemetry of a device nothing touches is framed
    /// too, under device_telemetry.apid_base plus its node id, as its
    /// port is counted; an APID so counted that is another's, or past
    /// eleven bits, is refused, naming the device and what to change.
    #[test]
    fn device_telemetry_under_yamcs_carries_a_counted_apid() {
        // "a" is drawn to the gateway, node id 0; "b" is touched by
        // nothing, node id 1.
        let yamcs = || {
            answering_yamcs(
                vec![
                    node("a", "i2c"),
                    node("b", "device-file"),
                    node("ground", "gateway_yamcs"),
                ],
                vec![link("a", &["ground"])],
            )
        };
        let g = yamcs();
        assert_eq!(besides_terminals(g.check()), Vec::new());
        let links = crate::graph::telemetry::of(&g).expect("sound");
        let b = links.iter().find(|l| l.source == "b").expect("b's link");
        assert_eq!(b.via, crate::graph::telemetry::Via::DeviceTelemetry);
        assert_eq!(b.apid, Some(0x301), "device_telemetry.apid_base plus 1");
        let used = crate::graph::telemetry::apids(&g).expect("sound");
        assert!(used.iter().any(|u| u.apid == 0x301
            && u.carries
                == crate::graph::telemetry::ApidCarries::DeviceTelemetry(
                    b.name.clone()
                )));

        // Under the beacon's.
        let g = with_section(yamcs(), "device_telemetry.apid_base", "0xFF");
        assert!(clashes(
            &g,
            "b",
            &["beacon.apid", "\"b\"'s telemetry", "0x100", "change"]
        ));

        // Under a gateway node's apid_base.
        let g = with_section(yamcs(), "device_telemetry.apid_base", "0x1FF");
        assert!(clashes(
            &g,
            "b",
            &["apid_base of \"ground\"", "\"b\"'s telemetry", "0x200"]
        ));

        // Past eleven bits.
        let g = with_section(yamcs(), "device_telemetry.apid_base", "0x7FF");
        assert!(clashes(
            &g,
            "b",
            &["device_telemetry.apid_base", "0x7ff", "lower"]
        ));

        // Under the radio, the same device's link carries no APID.
        let g = graph(
            vec![node("b", "device-file"), node("ground", "gateway_radio")],
            vec![],
        );
        let links = crate::graph::telemetry::of(&g).expect("sound");
        assert_eq!(links[0].apid, None);
    }

    /// A graph that answers to cFS, its section the design's example.
    ///
    /// # Arguments
    ///
    /// * `nodes` - Its nodes.
    /// * `links` - Its links.
    ///
    /// # Returns
    ///
    /// The graph, its `tcspecial.gateway` being `cfs`.
    fn answering_cfs(nodes: Vec<Node>, links: Vec<Link>) -> Graph {
        let mut said = crate::graph::parameters::flatten(&tcspecial());
        said.retain(|name, _| {
            crate::graph::parameters::needed(name).is_some_and(|needed| {
                needed.belongs(crate::gateway::GatewayKind::Cfs)
            })
        });
        for (name, value) in [
            ("gateway", "cfs"),
            ("sbn.release", "v7.0.1"),
            ("sbn.ident", "3b339a5e0f686cef822a5d6ea95004222ab7af33"),
            ("sbn.spacecraft_id", "0x42"),
            ("sbn.processor_id", "2"),
            ("sbn.local", "0.0.0.0:2234"),
            ("sbn.peer", "10.0.0.1:2234"),
            ("sbn.peer_processor_id", "1"),
            ("sbn.max_message", "32768"),
            ("msgid_range.first", "0x4200"),
            ("msgid_range.last", "0x42FF"),
            ("tcs_cmd.cmd_msgid", "0x4280"),
            ("tcs_cmd.response_msgid", "0x4200"),
            ("device_command.cmd_base", "0x4290"),
            ("device_command.response_base", "0x4210"),
            ("device_telemetry.tlm_base", "0x4220"),
            ("beacon.tlm_msgid", "0x4201"),
            ("cfe_time.epoch", "1980-01-01T00:00:00"),
            ("cfe_time.scale", "tai"),
            ("cfe_time.leap_seconds", "37"),
        ] {
            said.insert(name.to_string(), Scalar::of(value));
        }
        let mut g = graph(nodes, links);
        g.tcspecial = Some(crate::graph::parameters::nest(&said));
        g
    }

    /// Tells whether checking a graph finds a clash -- a port, message ID,
    /// APID or F´ ID shared or out of range -- on a node, saying everything
    /// wanted.
    ///
    /// # Arguments
    ///
    /// * `g`         - The graph.
    /// * `node_name` - The node the clash is reported on.
    /// * `wanted`    - Words the clash's message must all contain.
    ///
    /// # Returns
    ///
    /// Whether there is such a clash.
    fn clashes(g: &Graph, node_name: &str, wanted: &[&str]) -> bool {
        g.check().iter().any(|p| match p {
            Problem::Clash { node, why } => {
                node == node_name && wanted.iter().all(|w| why.contains(w))
            }
            _ => false,
        })
    }

    /// Whether a check says something about `node_name` containing every
    /// one of `wanted`.
    ///
    /// # Arguments
    ///
    /// * `g`         - The configuration checked.
    /// * `node_name` - The node the problem must be about, or `None` for a
    ///                 problem with the `tcspecial` section.
    /// * `wanted`    - Words every one of which the problem must say.
    ///
    /// # Returns
    ///
    /// `true` where some problem the check finds is about that node, or the
    /// section, and says every one of `wanted`.
    fn says(g: &Graph, node_name: Option<&str>, wanted: &[&str]) -> bool {
        g.check().iter().any(|p| match (p, node_name) {
            (Problem::BadNode { node, why }, Some(name)) => {
                node == name && wanted.iter().all(|w| why.contains(w))
            }
            (Problem::BadTcspecial { why }, None) => {
                wanted.iter().all(|w| why.contains(w))
            }
            _ => false,
        })
    }

    /// A configuration that answers to cFS, through a `gateway_cfs` node
    /// that sends on to a heater, is sound, and its message IDs are those
    /// the design lays out.
    #[test]
    fn a_graph_answering_to_cfs_is_sound() {
        let mut heater = node("heater", "network");
        heater
            .attributes
            .insert("address".into(), Scalar::of("127.0.0.1:5101"));
        let g = answering_cfs(
            vec![node("a", "i2c"), node("fsw", "gateway_cfs"), heater],
            vec![link("a", &["fsw"]), link("fsw", &["heater"])],
        );
        assert_eq!(besides_terminals(g.check()), Vec::new());
        let used = crate::graph::telemetry::msgids(&g).expect("sound");
        let id_of = |carries: &crate::graph::telemetry::Carries| {
            used.iter().find(|u| &u.carries == carries).map(|u| u.msgid)
        };
        use crate::graph::telemetry::Carries;
        assert_eq!(id_of(&Carries::SpacecraftCommands), Some(0x4280));
        assert_eq!(id_of(&Carries::NodeCommands(1)), Some(0x4291));
        assert_eq!(id_of(&Carries::NodeAnswers(2)), Some(0x4212));
        assert_eq!(id_of(&Carries::Gateway("fsw".into())), Some(0x4281));
        // "a" is node id 0, drawn into fsw: its tlm_base plus nought.
        assert_eq!(id_of(&Carries::Telemetry("a to fsw".into())), Some(0x4240));
    }

    /// A gateway_cfs node has no socket, says where what it sends on is
    /// published when it sends anything on, and states its tlm_base; and
    /// cmd_msgid is a gateway_cfs node's alone.
    #[test]
    fn a_cfs_gateway_states_message_ids_and_no_socket() {
        let mut fsw = node("fsw", "gateway_cfs");
        fsw.attributes
            .insert("address".into(), Scalar::of("10.0.0.1"));
        let g = answering_cfs(vec![node("a", "i2c"), fsw], vec![]);
        assert!(says(&g, Some("fsw"), &["take address out", "cmd_msgid"]));

        let mut fsw = node("fsw", "gateway_cfs");
        fsw.attributes.remove("cmd_msgid");
        let mut heater = node("heater", "network");
        heater
            .attributes
            .insert("address".into(), Scalar::of("127.0.0.1:5101"));
        let g =
            answering_cfs(vec![fsw, heater], vec![link("fsw", &["heater"])]);
        assert!(says(
            &g,
            Some("fsw"),
            &["a line leaves it", "say cmd_msgid"]
        ));

        let mut fsw = node("fsw", "gateway_cfs");
        fsw.attributes.remove("tlm_base");
        let g = answering_cfs(vec![node("a", "i2c"), fsw], vec![]);
        assert!(says(&g, Some("fsw"), &["say tlm_base"]));

        let mut ground = node("ground", "gateway_radio");
        ground
            .attributes
            .insert("cmd_msgid".into(), Scalar::of("0x4281"));
        let g = graph(vec![node("a", "i2c"), ground], vec![]);
        assert!(says(&g, Some("ground"), &["only that node has one"]));
    }

    /// A message ID outside the allotment, of the wrong type for its use, or
    /// used twice, is refused naming what it is for and the ID.
    #[test]
    fn the_allotment_is_held_to() {
        let with_fsw = |cmd: &str, tlm: &str| {
            let mut fsw = node("fsw", "gateway_cfs");
            fsw.attributes.insert("cmd_msgid".into(), Scalar::of(cmd));
            fsw.attributes.insert("tlm_base".into(), Scalar::of(tlm));
            answering_cfs(
                vec![node("a", "i2c"), fsw],
                vec![link("a", &["fsw"])],
            )
        };
        // Outside the range.
        let g = with_fsw("0x4381", "0x4240");
        assert!(clashes(
            &g,
            "fsw",
            &["cmd_msgid of \"fsw\"", "0x4381", "msgid_range"]
        ));
        // Telemetry's where a command's is wanted.
        let g = with_fsw("0x4241", "0x4240");
        assert!(clashes(&g, "fsw", &["0x4241", "reads as telemetry"]));
        // A command's where telemetry's is.
        let g = with_fsw("0x4281", "0x42C0");
        assert!(clashes(&g, "a", &["0x42c0", "reads as a command"]));
        // Two uses of one: the spacecraft's command ID.
        let g = with_fsw("0x4280", "0x4240");
        assert!(clashes(
            &g,
            "fsw",
            &["tcs_cmd.cmd_msgid", "both message ID 0x4280"]
        ));
        // A source landing on the beacon's.
        let g = with_fsw("0x4281", "0x4201");
        assert!(clashes(&g, "a", &["beacon.tlm_msgid", "0x4201"]));
    }

    /// A source whose largest datum would not fit in a cFS packet of
    /// `sbn.max_message` is refused naming the node and both sizes.
    #[test]
    fn a_datum_too_large_for_the_bus_is_refused() {
        // A read larger than the bus carries. One that nothing bounds is
        // held to what the bus carries, and so always fits.
        let mut large = node("a", "i2c");
        large.attributes.remove("world-out-type");
        large
            .attributes
            .insert("read_size".into(), Scalar::of("4096"));
        let g = answering_cfs(
            vec![large, node("fsw", "gateway_cfs")],
            vec![link("a", &["fsw"])],
        );
        let mut said =
            crate::graph::parameters::flatten(g.tcspecial.as_ref().unwrap());
        said.insert("sbn.max_message".into(), Scalar::of("1000"));
        let mut g = g;
        g.tcspecial = Some(crate::graph::parameters::nest(&said));
        assert!(says(&g, Some("a"), &["4096 bytes", "4112", "1000"]));

        let mut small = node("a", "i2c");
        small.attributes.insert("read_size".into(), Scalar::of("2"));
        let mut g2 = answering_cfs(
            vec![small, node("fsw", "gateway_cfs")],
            vec![link("a", &["fsw"])],
        );
        g2.tcspecial = g.tcspecial.clone();
        assert!(!says(&g2, Some("a"), &["bytes at once"]));
    }

    /// A cFS gateway under the radio, and a radio under cFS, are refused
    /// naming both kinds.
    #[test]
    fn a_cfs_gateway_under_the_radio_is_refused() {
        let g = graph(
            vec![node("a", "i2c"), node("fsw", "gateway_cfs")],
            vec![link("a", &["fsw"])],
        );
        assert!(says(&g, Some("fsw"), &["cfs", "radio"]));
        let g = answering_cfs(
            vec![node("a", "i2c"), node("ground", "gateway_radio")],
            vec![link("a", &["ground"])],
        );
        assert!(says(&g, Some("ground"), &["radio", "cfs"]));
    }

    /// A configuration whose F´ bridge model could not be made is refused as
    /// it is checked: a source drawn into the gateway_fprime node under a
    /// name F´ cannot give a channel, and two bridges whose IDs overlap.
    #[test]
    fn an_fprime_model_that_cannot_be_made_is_refused() {
        let named = |g: &Graph, node_name: &str, wanted: &str| {
            let problems = g.check();
            assert!(
                problems.iter().any(|p| matches!(
                    p,
                    Problem::Clash { node, why }
                        if node == node_name && why.contains(wanted)
                )),
                "{node_name} should be told about {wanted}: {problems:?}"
            );
        };

        let g = answering_fprime(
            vec![node("zone-temp", "i2c"), node("fsw", "gateway_fprime")],
            vec![link("zone-temp", &["fsw"])],
        );
        named(&g, "zone-temp", "letters, digits and underscores");

        let mut second = node("fsw2", "gateway_fprime");
        second
            .attributes
            .insert("bridge_base".to_string(), Scalar::of("10.0.0.3:7800"));
        second
            .attributes
            .insert("fprime_id_base".to_string(), Scalar::of("0x3004"));
        second
            .attributes
            .insert("address".to_string(), Scalar::of("10.0.0.1:5001"));
        let g = answering_fprime(
            vec![node("a", "i2c"), node("fsw", "gateway_fprime"), second],
            vec![link("a", &["fsw", "fsw2"])],
        );
        named(&g, "fsw2", "share an ID");
    }

    /// An F´ gateway in a configuration that answers to the radio is a
    /// vehicle answering to two kinds, and is refused naming both.
    #[test]
    fn an_fprime_gateway_under_the_radio_is_refused() {
        let g = graph(
            vec![node("a", "i2c"), node("fsw", "gateway_fprime")],
            vec![link("a", &["fsw"])],
        );
        assert!(
            g.check().iter().any(|p| matches!(
                p,
                Problem::BadNode { node, why } if node == "fsw"
                    && why.contains("fprime") && why.contains("radio")
            )),
            "{:?}",
            g.check()
        );
    }

    /// A configuration with nothing wrong with it is accepted.
    #[test]
    fn a_sound_graph_has_nothing_said_about_it() {
        let g = graph(
            vec![
                node("a", "i2c"),
                node("b", "compute"),
                node("c", "gateway_radio"),
            ],
            vec![link("a", &["b"]), link("b", &["c"])],
        );
        assert_eq!(besides_terminals(g.check()), Vec::new());
    }

    /// Every node that is opened says what opening it takes.
    ///
    /// The check the editor's laziness rests on. tcs-cfge requires nothing to
    /// be entered -- an editor that did would fight a person working out what
    /// they are describing -- so this is where a configuration is held to
    /// saying it all, and it says which node and what to add. A sensor with no
    /// address used to be found when the vehicle tried to open it.
    #[test]
    fn every_node_that_is_opened_says_what_that_takes() {
        // A graph of nodes that say nothing.
        let bare = |name: &str, node_type: &str| Node {
            name: name.to_string(),
            node_type: node_type.to_string(),
            group: None,
            attributes: BTreeMap::new(),
        };

        let g = graph(
            vec![bare("sensor", "i2c"), bare("ground", "gateway_radio")],
            vec![link("sensor", &["ground"])],
        );
        let problems = g.check();

        for (node, expected) in [("sensor", "path"), ("ground", "address")] {
            let said = problems
                .iter()
                .find_map(|p| match p {
                    Problem::BadNode { node: named, why } if named == node => {
                        Some(why.clone())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{node}: {problems:?}"));
            // The complaint names the node and the attribute to add, so that
            // tcs-verify can put a line number on it and a reader knows what to
            // type.
            assert!(said.contains(node), "{said}");
            assert!(said.contains(expected), "{said}");
        }

        // Reported on the node, which is the line a reader will look for.
        let said = problems
            .iter()
            .find(|p| matches!(p, Problem::BadNode { .. }))
            .unwrap();
        assert!(matches!(said.about(), About::Node(_)));

        // A computation and a log are not opened and are not asked: they have
        // rules of their own, and this one would tell them they are not
        // interfaces.
        let g = graph(
            vec![node("k", "compute"), node("c", "gateway_radio")],
            vec![link("k", &["c"])],
        );
        assert!(
            !g.check()
                .iter()
                .any(|p| matches!(p, Problem::BadNode { .. })),
            "{:?}",
            g.check()
        );

        // And what a node says has to be a thing its type knows. A misspelled
        // attribute is otherwise a value silently ignored -- a peripheral left
        // clocked at whatever the last program set.
        let mut said_wrong = node("sensor", "i2c");
        said_wrong
            .attributes
            .insert("max_speeed".to_string(), Scalar::of("1000000"));
        let g = graph(
            vec![said_wrong, node("c", "gateway_radio")],
            vec![link("sensor", &["c"])],
        );
        let complaint = g
            .check()
            .into_iter()
            .find_map(|p| match p {
                Problem::BadNode { why, .. } => Some(why),
                _ => None,
            })
            .expect("a misspelled attribute should be refused");
        assert!(complaint.contains("max_speeed"), "{complaint}");
    }

    /// An app node is held to what an app node may say.
    ///
    /// The rules are `crate::node::app`'s and are tested there; what
    /// is asked here is that this reaches them, and that what it says names
    /// the node -- an operator reading a report wants to know which of forty
    /// it is about.
    ///
    /// The graph is sound first, which is worth as much as the refusal: it is
    /// the statement that the three kinds can be linked the way their
    /// interfaces say. `through` carries both streams, each on an interface
    /// of its own; `fore` takes a sensor's readings and answers with
    /// commands, which is what the ground does; and `back` is asked and
    /// answers, which is what a device does.
    #[test]
    fn an_app_node_is_held_to_what_it_may_say() {
        let mut sensor = node_at("a", "i2c", 0);
        let mut answers = node_at("b", "i2c", 1);
        for one in [&mut sensor, &mut answers] {
            // Written to, so each says what asks it for a reading.
            one.attributes
                .insert("trigger".to_string(), Scalar::of("[55]"));
            // And sending what the apps take, which is bytes, two at a
            // time.
            one.attributes.remove("world-out-type");
            one.attributes
                .insert("read_size".to_string(), Scalar::of("2"));
        }
        // Each app that sends says how much it may send at once.
        let app = |name: &str, node_type: &str| {
            let mut made = node(name, node_type);
            made.attributes
                .insert("world-out-type".to_string(), Scalar::of("bytes(64)"));
            made
        };

        let sound = graph(
            vec![
                sensor,
                answers,
                app("through", "app_all_veh"),
                node("fore", "app_device_veh"),
                app("back", "app_gateway_veh"),
                node("c", "gateway_radio"),
            ],
            vec![
                link("a.world-out", &["through.world-in"]),
                link("through.world-out", &["c.world-in"]),
                link("c.moc-out", &["through.moc-in", "back.moc-in"]),
                link("through.moc-out", &["a.moc-in"]),
                link("b.world-out", &["fore.world-in", "c.world-in"]),
                link("fore.moc-out", &["b.moc-in"]),
                link("back.world-out", &["c.world-in"]),
            ],
        );
        assert_eq!(
            sound
                .check()
                .iter()
                .map(|p| p.describe())
                .collect::<Vec<String>>(),
            Vec::<String>::new()
        );

        // A node of this type that names no program is a node the vehicle
        // cannot start, and it is said here rather than at startup.
        let mut g = sound.clone();
        g.nodes
            .iter_mut()
            .find(|n| n.name == "fore")
            .expect("the node")
            .attributes
            .clear();
        let said = g
            .check()
            .iter()
            .find_map(|p| match p {
                Problem::BadNode { node, why } if node == "fore" => {
                    Some(why.clone())
                }
                _ => None,
            })
            .expect("a node with no program");
        assert!(said.contains("executable is not set"), "{said}");
        assert!(said.contains("app_device_veh"), "{said}");
    }

    /// A configuration must say what tcspecial itself is configured with.
    ///
    /// A graph describes what the vehicle carries and what is done with it,
    /// and none of that reaches the ground until something says where commands
    /// are taken and where beacons go. Required rather than defaulted for the
    /// reason the attributes inside it are: a configuration that has not been
    /// asked the question has not answered it.
    #[test]
    fn a_configuration_says_what_tcspecial_is_configured_with() {
        let mut g = graph(
            vec![node("a", "i2c"), node("c", "gateway_radio")],
            vec![link("a", &["c"])],
        );
        assert_eq!(
            besides_terminals(g.check()),
            Vec::new(),
            "this one is sound"
        );

        g.tcspecial = None;
        let problems = g.check();
        assert!(problems.contains(&Problem::NoTcspecial), "{problems:?}");
        let said = problems
            .iter()
            .find(|p| **p == Problem::NoTcspecial)
            .unwrap();
        // Reported on the section, which is where it would have to be
        // written, and the complaint says what the section is for.
        assert_eq!(said.about(), About::Section("tcspecial"));
        for word in ["tcspecial", "commands", "beacons"] {
            assert!(said.describe().contains(word), "{}", said.describe());
        }
    }

    /// A section that is there and does not hold together is refused by its
    /// own words.
    ///
    /// Two sets of rules behind this, and neither of them written twice: what
    /// the section may say is `graph::parameters`, and what the values have to
    /// be is the struct the command interpreter itself reads. A mistake is one
    /// complaint wherever the section is written.
    #[test]
    fn a_tcspecial_section_that_does_not_hold_together_is_refused() {
        let wrong = [
            // A name belonging to nothing, at the top of the section and
            // under a subsection: both are a value silently ignored if they
            // are not refused.
            ("beacon_adress", "0.0.0.0:5550", "beacon_adress"),
            ("beacon.adress", "0.0.0.0:5550", "beacon.adress"),
            // A command interface that is only half stated, which is the way
            // one attribute carrying two things goes wrong.
            ("tcs_cmd.recv", "0.0.0.0", "address:port"),
            // A port that is not one.
            ("own_port", "nought", "own_port"),
            // And a beacon address with no port, which is the rule the
            // command interpreter's own struct knows: beacons go from one
            // socket to another, each written address:port.
            ("beacon.send", "10.0.0.1", "address:port"),
            ("beacon.recv", "127.0.0.1:0", "port 0"),
        ];

        for (attribute, value, expected) in wrong {
            let mut g = graph(
                vec![node("a", "i2c"), node("c", "gateway_radio")],
                vec![link("a", &["c"])],
            );
            let mut flat = crate::graph::parameters::flatten(
                g.tcspecial.as_ref().unwrap(),
            );
            flat.insert(attribute.to_string(), Scalar::of(value));
            g.tcspecial = Some(crate::graph::parameters::nest(&flat));

            let problems = g.check();
            let said = problems
                .iter()
                .find_map(|p| match p {
                    Problem::BadTcspecial { why } => Some(why.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| {
                    panic!("{attribute} = {value}: {problems:?}")
                });
            assert!(
                said.contains(expected),
                "{attribute} = {value} was refused as {said:?}"
            );
            assert_eq!(
                bad_tcspecial(&problems),
                1,
                "{attribute} = {value} was said more than once: {problems:?}"
            );
        }
    }

    /// How many complaints there are about the section.
    ///
    /// # Arguments
    ///
    /// * `problems` - What `check` found.
    ///
    /// # Returns
    ///
    /// How many of them are [`Problem::BadTcspecial`].
    fn bad_tcspecial(problems: &[Problem]) -> usize {
        problems
            .iter()
            .filter(|p| matches!(p, Problem::BadTcspecial { .. }))
            .count()
    }

    /// A section with an attribute left out is told so once.
    ///
    /// The ground links' ports are worked out from the section too, and that
    /// check comes before the section's own: it used to refuse the section in
    /// the same words, and a run limited to a few errors spent one of them on
    /// the second copy.
    #[test]
    fn a_section_left_unfinished_is_told_so_once() {
        for left_out in [
            "tcs_cmd.recv",
            "device_command.source_base",
            "device_telemetry.dest_base",
            "beacon.send",
        ] {
            // A device nothing touches, so its telemetry is the section's,
            // and a ground link with nothing on it: both of what the example
            // had when the section was half written.
            let mut g = graph(
                vec![node("a", "i2c"), node("c", "gateway_radio")],
                Vec::new(),
            );
            let mut flat = crate::graph::parameters::flatten(
                g.tcspecial.as_ref().unwrap(),
            );
            flat.remove(left_out);
            g.tcspecial = Some(crate::graph::parameters::nest(&flat));

            let problems = g.check();
            assert_eq!(bad_tcspecial(&problems), 1, "{left_out}: {problems:?}");
        }
    }

    /// A device that is read takes nothing unless it says what asks it.
    ///
    /// The rule: what is written to a device that is read is what asks it for
    /// a reading, and the trigger is the asking. A link delivering into a
    /// device with no trigger has nowhere to go, and the usual cause is a
    /// link drawn to the wrong node -- which is a mistake nothing else in the
    /// configuration would reveal.
    #[test]
    fn a_device_that_is_read_takes_nothing_without_a_trigger() {
        // A sensor read into a computation, with something delivered back
        // into it.
        let g = graph(
            vec![
                node("sensor", "i2c"),
                node("k", "compute"),
                node("gateway", "gateway_radio"),
            ],
            vec![
                link("sensor", &["k"]),
                link("k", &["gateway"]),
                link("gateway", &["sensor"]),
            ],
        );
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::UntriggeredInput { node, from }
                    if node == "sensor" && from == "gateway"
            )),
            "{problems:?}"
        );
        // Reported on the device, which is where a trigger would be written.
        let said = problems
            .iter()
            .find(|p| matches!(p, Problem::UntriggeredInput { .. }))
            .unwrap();
        assert_eq!(said.about(), About::Node("sensor".to_string()));
        assert!(said.describe().contains("trigger"), "{}", said.describe());

        // And with a trigger it is allowed: the device answers what it is
        // asked, which is what a trigger says.
        let mut nodes = vec![
            node("sensor", "i2c"),
            node("k", "compute"),
            node("gateway", "gateway_radio"),
        ];
        nodes[0]
            .attributes
            .insert("trigger".to_string(), Scalar::of("01"));
        let g = graph(
            nodes,
            vec![
                link("sensor", &["k"]),
                link("k", &["gateway"]),
                link("gateway", &["sensor"]),
            ],
        );
        assert!(
            !g.check()
                .iter()
                .any(|p| matches!(p, Problem::UntriggeredInput { .. })),
            "{:?}",
            g.check()
        );
    }

    /// A node of this kind, at a place of its own.
    ///
    /// The `node` helper gives every node of a kind the same attributes,
    /// which for a device on a bus is the same address: several of them in one
    /// graph are several devices at one place, which is refused -- see
    /// `two_nodes_may_not_want_one_thing`. A test about something else wants
    /// them apart, and `which` is what tells them apart.
    ///
    /// # Arguments
    ///
    /// * `name`      - The node's name.
    /// * `node_type` - Its type, as a configuration spells it.
    /// * `which`     - What sets it apart: added to the address of a bus
    ///                 device or the port of a network node, and in the
    ///                 path of anything else.
    ///
    /// # Returns
    ///
    /// The node.
    fn node_at(name: &str, node_type: &str, which: u16) -> Node {
        let mut made = node(name, node_type);
        match node_type {
            "i2c" => {
                made.attributes.insert(
                    "address".to_string(),
                    Scalar::of(format!("{:#04x}", 0x48 + which)),
                );
            }
            "network" => {
                made.attributes.insert(
                    "address".to_string(),
                    Scalar::of(format!("127.0.0.1:{}", 5100 + which)),
                );
            }
            _ => {
                made.attributes.insert(
                    "path".to_string(),
                    Scalar::of(format!("/dev/{node_type}-{which}")),
                );
            }
        }
        made
    }

    /// Two nodes may not want one device, one place on a bus, one line or one
    /// socket.
    ///
    /// Neither could be opened beside the other: two nodes on one device file
    /// split its stream between them and each report part of it as though it
    /// were the whole, two at one address cannot both bind it, two at one
    /// place on a bus are each other's answers, and the kernel gives a line
    /// to one request at a time.
    ///
    /// What is shared by design is not a claim, and that is the other half of
    /// the rule: the thermostat's two sensors share an I2C bus, its three
    /// sensors are read together, and its two heaters share a chip.
    #[test]
    fn two_nodes_may_not_want_one_thing() {
        let two = |first: Node, second: Node| {
            graph(
                vec![first, second, node("gateway", "gateway_radio")],
                vec![link("a", &["gateway"]), link("b", &["gateway"])],
            )
        };
        let wanted = |g: &Graph| -> Option<String> {
            g.check().into_iter().find_map(|p| match p {
                Problem::TwoNodesWantOneThing { message, .. } => Some(message),
                _ => None,
            })
        };
        let named = |kind: &str, name: &str| {
            let mut made = node(kind, kind);
            made.name = name.to_string();
            made
        };

        // One device file, which is one stream split between two.
        let first = named("device-file", "a");
        let mut second = named("device-file", "b");
        let said = wanted(&two(first.clone(), second.clone()))
            .expect("two nodes on one device file");
        assert!(said.contains("/dev/urandom"), "{said}");
        assert!(said.contains("\"a\"") && said.contains("\"b\""), "{said}");

        // And two device files are two devices.
        second
            .attributes
            .insert("path".to_string(), Scalar::of("/dev/zero"));
        assert_eq!(wanted(&two(first.clone(), second.clone())), None);

        // One place on one bus. The bus itself is shared: that is what a bus
        // is for.
        let mut here = named("i2c", "a");
        let mut there = named("i2c", "b");
        assert!(
            wanted(&two(here.clone(), there.clone()))
                .expect("two devices at one address")
                .contains("0x48"),
            "the address is what collides"
        );
        there
            .attributes
            .insert("address".to_string(), Scalar::of("0x49"));
        assert_eq!(
            wanted(&two(here.clone(), there.clone())),
            None,
            "two addresses on one bus are two devices"
        );
        here.attributes
            .insert("path".to_string(), Scalar::of("/dev/i2c-2"));
        assert_eq!(wanted(&two(here, there)), None, "and so are two buses");

        // One line of one chip. The chip is shared and the line is not.
        let mut watching = named("gpio_in", "a");
        let mut driving = named("gpio_out", "b");
        driving
            .attributes
            .insert("lines".to_string(), Scalar::of("5,6,7"));
        let said = wanted(&two(watching.clone(), driving.clone()))
            .expect("two nodes on one line");
        assert!(said.contains("line 5"), "{said}");
        assert!(
            said.contains("/dev/gpiochip0"),
            "the chip is worth naming too: {said}"
        );
        driving
            .attributes
            .insert("lines".to_string(), Scalar::of("6,7,8"));
        assert_eq!(
            wanted(&two(watching.clone(), driving.clone())),
            None,
            "a chip is shared, which is the point of a chip"
        );

        // One socket, however the host is spelled: localhost and 127.0.0.1
        // are one host everywhere else in these rules.
        let mut mine = named("network", "a");
        let mut theirs = named("network", "b");
        theirs
            .attributes
            .insert("address".to_string(), Scalar::of("localhost:5100"));
        let said = wanted(&two(mine.clone(), theirs.clone()))
            .expect("two nodes at one port");
        assert!(said.contains("5100"), "{said}");
        theirs
            .attributes
            .insert("address".to_string(), Scalar::of("localhost:5101"));
        assert_eq!(wanted(&two(mine.clone(), theirs.clone())), None);

        // A Unix socket is named by a file, so it collides like a file: two
        // nodes with one path are one socket.
        let named_socket = |name: &str| {
            let mut made = named("network", name);
            made.attributes
                .insert("protocol".to_string(), Scalar::of("unix_stream"));
            made.attributes
                .insert("address".to_string(), Scalar::of("/tmp/node.sock"));
            made.attributes
                .insert("max_length".to_string(), Scalar::of("64"));
            made.attributes
                .insert("read_timeout".to_string(), Scalar::of("none"));
            made
        };
        let said = wanted(&two(named_socket("a"), named_socket("b")))
            .expect("one socket path");
        assert!(said.contains("/tmp/node.sock"), "{said}");

        // And a path is a path, whichever kind of node opens it: a device
        // file on the socket's path is the same collision from the other
        // side, which is why every path is one kind of claim.
        let mut over_it = named("device-file", "b");
        over_it
            .attributes
            .insert("path".to_string(), Scalar::of("/tmp/node.sock"));
        assert!(
            wanted(&two(named_socket("a"), over_it)).is_some(),
            "a device file and a socket on one path collide"
        );

        // And a node is not told it collides with itself.
        mine.attributes
            .insert("address".to_string(), Scalar::of("127.0.0.1:5102"));
        watching
            .attributes
            .insert("lines".to_string(), Scalar::of("3,4,5"));
        assert_eq!(wanted(&two(mine, watching)), None);
    }

    /// Discrete lines are joined by the terminals their type has: a
    /// thermostat's decision reaches a `gpio_out`, and is refused at a
    /// `gpio_in`, whose way in takes world data.
    ///
    /// What a `direction` was once checked against the links for, the type
    /// says now, and the terminals hold every link to it: a heater written as
    /// a `gpio_in` cannot be driven by anything a thermostat says.
    #[test]
    fn lines_are_joined_by_the_terminals_of_their_type() {
        let crossed = |node_type: &str| {
            graph(
                vec![
                    node("sensor", "i2c"),
                    node("thermostat", "compute"),
                    node("heaters", node_type),
                ],
                vec![
                    link("sensor", &["thermostat"]),
                    link("thermostat.moc-out", &["heaters"]),
                ],
            )
            .check()
            .into_iter()
            .filter(|p| matches!(p, Problem::CrossedStreams { .. }))
            .count()
        };
        assert_eq!(crossed("gpio_out"), 0);
        assert_eq!(crossed("gpio_in"), 1, "a heater that only watches");
    }

    /// Discrete lines are never asked for a trigger, though a gpio_inout is
    /// driven and read and a gpio_in may be asked at its world-in: they
    /// cannot be triggered, and what arrives at them asks by being itself.
    #[test]
    fn discrete_lines_are_not_asked_for_a_trigger() {
        let mut heater = node("heater", "gpio_inout");
        heater
            .attributes
            .insert("state_interval".to_string(), Scalar::of("1 s"));
        let g = graph(
            vec![
                node("sensor", "i2c"),
                node("thermostat", "compute"),
                heater,
                node("gateway", "gateway_radio"),
            ],
            vec![
                link("sensor", &["thermostat"]),
                link("thermostat.moc-out", &["heater"]),
                link("heater.world-out", &["gateway"]),
            ],
        );
        assert!(
            !g.check()
                .iter()
                .any(|p| matches!(p, Problem::UntriggeredInput { .. })),
            "{:?}",
            g.check()
        );
    }

    /// A device that is only driven needs no trigger.
    ///
    /// A heater, a valve, a latch: nothing is read from it, so there is
    /// nothing to ask it for, and a trigger on one would be bytes written
    /// before a read that never happens. Requiring one would be requiring an
    /// attribute that means nothing -- which is how a rule gets worked around
    /// instead of obeyed, and the shipped thermostat is exactly this shape.
    #[test]
    fn a_device_that_is_only_driven_needs_no_trigger() {
        let g = graph(
            vec![
                node("sensor", "i2c"),
                node("thermostat", "compute"),
                node("heaters", "gpio_out"),
            ],
            vec![
                link("sensor", &["thermostat"]),
                link("thermostat", &["heaters"]),
            ],
        );
        assert!(
            !g.check()
                .iter()
                .any(|p| matches!(p, Problem::UntriggeredInput { .. })),
            "{:?}",
            g.check()
        );
    }

    /// The rule is about devices and nothing else.
    ///
    /// A computation, a log and the ground link all take inputs and none of
    /// them is a thing the vehicle carries: a trigger would mean nothing on
    /// any of them, and asking for one would make every configuration
    /// unwritable. A device that is a program is a device and is still not
    /// asked, for the reason the rule itself gives: what asks it is the datum
    /// that arrives, there being nothing else it is given.
    #[test]
    fn only_a_device_is_asked_for_a_trigger() {
        for node_type in ["compute", "log", "gateway_radio"] {
            assert!(!node("x", node_type).is_device(), "{node_type}");
        }
        for node_type in [
            "i2c",
            "spi",
            "serial",
            "hdlc",
            "can",
            "iio",
            "evdev",
            "phc",
            "v4l2",
            "usb",
            "bluetooth",
            "rpmsg",
            "network",
            "device-file",
            "gpio_in",
            "gpio_out",
            "gpio_inout",
        ] {
            assert!(node("x", node_type).is_device(), "{node_type}");
        }
        // The two types that are programs: devices, and asked for no
        // trigger. One of them cannot even be written to.
        for node_type in ["app_dev", "app_all_dev"] {
            assert!(node("x", node_type).is_device(), "{node_type}");
        }
        let g = graph(
            vec![node("bay", "app_all_dev"), node("gateway", "gateway_radio")],
            vec![link("bay", &["gateway"]), link("gateway", &["bay"])],
        );
        assert!(
            !g.check()
                .iter()
                .any(|p| matches!(p, Problem::UntriggeredInput { .. })),
            "{:?}",
            g.check()
        );

        // And a type nothing recognises is not a device: it is refused by
        // name already, and a second complaint about a trigger would bury the
        // one that says what is actually wrong.
        assert!(!node("x", "contraption").is_device());
    }

    /// A link naming a node that is not there is refused, saying which.
    ///
    /// The first check the architecture promises, and the one that makes a
    /// configuration checkable at all.
    #[test]
    fn a_link_to_nowhere_is_refused() {
        let g = graph(vec![node("a", "i2c")], vec![link("a", &["nowhere"])]);
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::NoSuchNode { missing, .. } if missing == "nowhere"
            )),
            "{problems:?}"
        );
        // And the complaint names the link, so a file with twenty of them can
        // be read.
        let said = problems[0].describe();
        assert!(said.contains("nowhere"), "{said}");
    }

    /// Two links into one input are refused.
    ///
    /// The check that keeps a mean from averaging one reading with itself
    /// while another never arrives.
    #[test]
    fn one_input_may_be_bound_once() {
        let g = graph(
            vec![node("a", "i2c"), node("b", "i2c"), node("m", "compute")],
            vec![link("a", &["m.in0"]), link("b", &["m.in0"])],
        );
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::InputBoundTwice { node, input }
                    if node == "m" && input == "in0"
            )),
            "{problems:?}"
        );

        // Different inputs of the same node are fine, which is what a mean
        // over three sensors is.
        let g = graph(
            vec![node("a", "i2c"), node("b", "i2c"), node("m", "compute")],
            vec![link("a", &["m.in0"]), link("b", &["m.in1"])],
        );
        assert!(!g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::InputBoundTwice { .. })));
    }

    /// A link with several destinations is the "T", and is not a fault.
    #[test]
    fn one_link_may_reach_several_places() {
        // A thermostat, which takes the kelvin the conversion sends.
        let mut m = node("m", "compute");
        m.attributes.clear();
        for (attribute, value) in [
            ("function", "thermostat"),
            ("setpoint", "293.15"),
            ("half_band", "1"),
            ("type-in", "kelvin"),
            ("type-out", "u8"),
        ] {
            m.attributes
                .insert(attribute.to_string(), Scalar::of(value));
        }
        let g = graph(
            vec![node("k", "compute"), node("gateway", "gateway_radio"), m],
            vec![link("k", &["gateway", "m.in0"])],
        );
        assert_eq!(
            besides_terminals(g.check()),
            Vec::new(),
            "a fan-out was refused"
        );
    }

    /// Two nodes of one name are refused.
    #[test]
    fn a_name_belongs_to_one_node() {
        let g = graph(vec![node("a", "i2c"), node("a", "spi")], Vec::new());
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::DuplicateNode { .. })));
    }

    /// A part that sends and is not asked states no rate: a
    /// `polling_interval` on one is refused, naming the type. The same is
    /// taken on a part that originates nothing, and on one that sends and is
    /// asked.
    #[test]
    fn a_part_that_sends_states_no_rate() {
        let paced = |node_type: &str, pairs: &[(&str, &str)]| {
            let mut g = graph(
                vec![node("a", node_type), node("b", "gateway_radio")],
                vec![link("a", &["b"])],
            );
            for (name, value) in pairs {
                g.nodes[0].attributes.insert(
                    (*name).to_string(),
                    crate::endpoint_config::Scalar::of(*value),
                );
            }
            g.check()
        };
        let refused = |found: &[Problem]| {
            found.iter().any(|p| {
                matches!(
                    p,
                    Problem::RateOnASender { node, .. } if node == "a"
                )
            })
        };

        for sender in [
            "network", "serial", "hdlc", "can", "rpmsg", "iio", "gpio_in",
        ] {
            let found = paced(sender, &[("polling_interval", "1 s")]);
            assert!(refused(&found), "{sender}: {found:?}");
            let said = found
                .iter()
                .find(|p| matches!(p, Problem::RateOnASender { .. }))
                .expect("the refusal")
                .describe();
            assert!(
                said.contains(sender) && said.contains("polling_interval"),
                "{said}"
            );

            // Asked on a timer of its own, it is not refused for that.
            let found = paced(
                sender,
                &[("trigger", "[55]"), ("polling_interval", "1 s")],
            );
            assert!(!refused(&found), "{sender} asked: {found:?}");
        }
        for quiet in ["i2c", "spi", "device-file"] {
            assert!(
                !refused(&paced(quiet, &[("polling_interval", "1 s")])),
                "{quiet}"
            );
        }
    }

    /// A node states one rate, asked or not, and a `read_delay` means nothing
    /// without a trigger.
    ///
    /// `polling_interval` is how often a node is polled, asked or not;
    /// `read_delay` is how long the part takes to answer, so it says nothing
    /// about a node nothing asks. The two names `polling_interval` had are
    /// refused, each saying what it is now.
    #[test]
    fn a_node_is_asked_or_it_is_polled() {
        let driven = |pairs: &[(&str, &str)]| {
            let mut g = graph(
                vec![node("a", "i2c"), node("b", "gateway_radio")],
                vec![link("a", &["b"])],
            );
            for (name, value) in pairs {
                g.nodes[0].attributes.insert(
                    (*name).to_string(),
                    crate::endpoint_config::Scalar::of(*value),
                );
            }
            besides_terminals(g.check())
        };

        assert_eq!(
            driven(&[("trigger", "[55]"), ("polling_interval", "1 s")]),
            Vec::new()
        );
        assert_eq!(driven(&[("polling_interval", "1 s")]), Vec::new());
        assert_eq!(
            driven(&[
                ("trigger", "[55]"),
                ("polling_interval", "1 s"),
                ("read_delay", "2 ms")
            ]),
            Vec::new()
        );

        let found = driven(&[("read_delay", "2 ms")]);
        assert!(
            found.contains(&Problem::ReadDelayWithoutTrigger {
                node: "a".into()
            }),
            "{found:?}"
        );

        // The old names, each refused with the new one.
        for old in ["poll_interval", "trigger_interval"] {
            let found = driven(&[("trigger", "[55]"), (old, "1 s")]);
            let wanted = format!("{old} is polling_interval now");
            assert!(
                found.iter().any(|p| p.describe().contains(&wanted)),
                "{old}: {found:?}"
            );
        }
    }

    /// A node that has to be polled says how often, or is in a group that
    /// does, and is refused otherwise, saying why it has to be. One that is
    /// only written to, and one whose data comes of itself, says nothing.
    #[test]
    fn what_has_to_be_polled_says_how_often() {
        let refusals = |node_type: &str,
                        read: bool,
                        pairs: &[(&str, &str)]|
         -> Vec<String> {
            let mut g = graph(
                vec![node("a", node_type), node("b", "gateway_radio")],
                vec![if read {
                    link("a", &["b"])
                } else {
                    link("b", &["a"])
                }],
            );
            // Which the fixture states, so as to be sound.
            g.nodes[0].attributes.remove("polling_interval");
            for (name, value) in pairs {
                if *name == "group" {
                    g.nodes[0].group = Some((*value).to_string());
                    continue;
                }
                g.nodes[0]
                    .attributes
                    .insert((*name).to_string(), Scalar::of(*value));
            }
            g.check()
                .iter()
                .filter(|p| matches!(p, Problem::NoPollingInterval { .. }))
                .map(Problem::describe)
                .collect()
        };
        let wave = [("function", "rectangular_wave")];
        let asked = [("trigger", "[55]")];

        for (node_type, pairs, why) in [
            (
                "i2c",
                &[][..],
                "a device of type i2c says nothing until it is read",
            ),
            ("spi", &[][..], "until it is read"),
            ("device-file", &[][..], "until it is read"),
            ("i2c", &asked[..], "until it is read"),
            ("serial", &asked[..], "only when its trigger asks"),
            ("compute", &wave[..], "a rectangular wave"),
        ] {
            let said = refusals(node_type, true, pairs);
            assert_eq!(said.len(), 1, "{node_type} {pairs:?}: {said:?}");
            assert!(said[0].contains(why), "{}", said[0]);
            assert!(said[0].contains("polling_interval: \"1 s\""), "{said:?}");

            for rate in [
                ("polling_interval", "1 s"),
                ("group", "temps"),
                // Told its new name instead.
                ("poll_interval", "1 s"),
            ] {
                let mut pairs = pairs.to_vec();
                pairs.push(rate);
                let said = refusals(node_type, true, &pairs);
                assert!(said.is_empty(), "{node_type} {rate:?}: {said:?}");
            }
        }
        assert!(refusals("i2c", false, &[]).is_empty(), "only driven");
        assert!(refusals("serial", true, &[]).is_empty(), "it sends");
        assert!(refusals("gpio_out", true, &[]).is_empty(), "passes on");
    }

    /// A group must exist, must read on a readable interval, and owns it.
    #[test]
    fn a_group_owns_the_interval_of_everything_in_it() {
        let mut g = graph(
            vec![node("a", "i2c"), node("b", "gateway_radio")],
            vec![link("a", &["b"])],
        );
        g.nodes[0].group = Some("temps".to_string());
        g.nodes[0].attributes.remove("polling_interval");

        // Named and not declared.
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::NoSuchGroup { .. })));

        g.groups.push(Group {
            name: "temps".to_string(),
            polling_interval: "3 s".to_string(),
        });
        assert_eq!(besides_terminals(g.check()), Vec::new());

        // A member may not state an interval of its own: two sensors in one
        // group with intervals each is a configuration disagreeing with
        // itself.
        g.nodes[0].attributes.insert(
            "interval".to_string(),
            crate::endpoint_config::Scalar::of("1 s"),
        );
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::IntervalInAGroup { .. })));

        // Nor `polling_interval`, asked or not: a group says when the nodes
        // in it are read, however they are driven.
        for asked in [false, true] {
            let mut g = graph(
                vec![node("a", "i2c"), node("b", "gateway_radio")],
                vec![link("a", &["b"])],
            );
            g.nodes[0].group = Some("temps".to_string());
            g.groups.push(Group {
                name: "temps".to_string(),
                polling_interval: "3 s".to_string(),
            });
            g.nodes[0].attributes.insert(
                "polling_interval".to_string(),
                crate::endpoint_config::Scalar::of("1 s"),
            );
            if asked {
                g.nodes[0].attributes.insert(
                    "trigger".to_string(),
                    crate::endpoint_config::Scalar::of("[55]"),
                );
            }
            let found = g.check();
            assert!(
                found.iter().any(|p| matches!(
                    p,
                    Problem::IntervalInAGroup { attribute, .. }
                        if *attribute == "polling_interval"
                )),
                "asked {asked}, in a group, should be refused: {found:?}"
            );
        }

        // And an interval that cannot be read is said so.
        let mut g = graph(Vec::new(), Vec::new());
        g.groups.push(Group {
            name: "temps".to_string(),
            polling_interval: "soon".to_string(),
        });
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::BadInterval { .. })));
    }

    /// A group nothing is in is refused, as tcs-cfge has always marked it.
    #[test]
    fn a_group_with_nothing_in_it_is_refused() {
        let mut g = graph(
            vec![node("a", "i2c"), node("b", "gateway_radio")],
            vec![link("a", &["b"])],
        );
        g.groups.push(Group {
            name: "temps".to_string(),
            polling_interval: "3 s".to_string(),
        });
        let problems = besides_terminals(g.check());
        assert_eq!(
            problems,
            vec![Problem::EmptyGroup {
                group: "temps".to_string()
            }]
        );
        assert_eq!(problems[0].severity(), Severity::Error);

        g.nodes[0].group = Some("temps".to_string());
        g.nodes[0].attributes.remove("polling_interval");
        assert_eq!(besides_terminals(g.check()), Vec::new());
    }

    /// Leaves out the warnings for terminals nothing is linked to.
    ///
    /// For the tests of other rules, whose small graphs link what the rule
    /// is about and nothing else: a sensor's `moc-in` and a gateway's
    /// `moc-out` left unlinked are warned about, and that warning has tests
    /// of its own below.
    ///
    /// # Arguments
    ///
    /// * `problems` - What a check found.
    ///
    /// # Returns
    ///
    /// The same problems, less those warnings.
    fn besides_terminals(problems: Vec<Problem>) -> Vec<Problem> {
        problems
            .into_iter()
            .filter(|p| !matches!(p, Problem::UnlinkedTerminal { .. }))
            .collect()
    }

    /// A node nothing links to or from is named.
    ///
    /// More likely a mistake than an intention, and the kind a reader of the
    /// file would not notice: a vehicle node placed and never connected is
    /// given nothing and gives nothing to anyone.
    #[test]
    fn a_node_with_no_links_is_named() {
        let g = graph(vec![node("lonely", "null-device")], Vec::new());
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::Unconnected { node } if node == "lonely"
            )),
            "{problems:?}"
        );
    }

    /// A device with no links is not: its telemetry goes to the ground over
    /// the link the `tcspecial` section describes. See
    /// `crate::graph::telemetry`.
    #[test]
    fn a_device_with_no_links_reports_to_the_ground() {
        let g = graph(vec![node("sensor", "i2c")], Vec::new());
        let problems = g.check();
        assert!(
            !problems.iter().any(|p| matches!(
                p,
                Problem::Unconnected { .. } | Problem::NodeOnNoLink { .. }
            )),
            "{problems:?}"
        );
    }

    /// Bases with no room for the devices counted from them are refused.
    #[test]
    fn a_telemetry_base_with_no_room_is_refused() {
        // Two devices nothing in the drawing touches, so both report over
        // the section's links: the second is counted on by one.
        let mut g = graph(vec![node("a", "i2c"), node("b", "i2c")], Vec::new());
        let section = g.tcspecial.as_mut().expect("the helper's section");
        let mut flat = crate::graph::parameters::flatten(section);
        flat.insert(
            "device_telemetry.dest_base".to_string(),
            Scalar::of("127.0.0.1:65535"),
        );
        *section = crate::graph::parameters::nest(&flat);
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadTcspecial { why } if why.contains("65535")
            )),
            "{problems:?}"
        );
    }

    /// A ground link that only sends needs no address of its own, and one
    /// that receives does.
    #[test]
    fn a_ground_link_that_receives_says_where() {
        let mut sends = node("gateway", "gateway_radio");
        sends.attributes.remove("address");
        let g = graph(
            vec![node("a", "i2c"), sends.clone()],
            vec![link("a", &["gateway"])],
        );
        assert_eq!(besides_terminals(g.check()), Vec::new());

        let mut g =
            graph(vec![sends, node("thermostat", "compute")], Vec::new());
        g.commands = vec![CommandBinding {
            from: "gateway".to_string(),
            sets: "thermostat.setpoint".to_string(),
        }];
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadNode { node, why }
                    if node == "gateway" && why.contains("address and port")
            )),
            "{problems:?}"
        );
    }

    /// A command binding counts as a connection, at both of its ends.
    ///
    /// A gateway link exists to carry commands as much as telemetry, and a
    /// computation whose setpoint is the only thing the ground sets is reached
    /// by the binding and by nothing else. Judged by links alone both would be
    /// called unconnected, and a correct configuration refused.
    #[test]
    fn a_command_binding_connects_both_of_its_ends() {
        let mut g = graph(
            vec![
                node("gateway", "gateway_radio"),
                node("thermostat", "compute"),
            ],
            Vec::new(),
        );
        g.commands = vec![CommandBinding {
            from: "gateway".to_string(),
            sets: "thermostat.setpoint".to_string(),
        }];

        let problems = g.check();
        assert!(
            !problems
                .iter()
                .any(|p| matches!(p, Problem::Unconnected { .. })),
            "neither end of a binding is unconnected: {problems:?}"
        );
    }

    /// A binding written twice is refused, so that nothing depends on which
    /// copy is taken; one gateway node and another may bind one attribute.
    #[test]
    fn a_binding_written_twice_is_refused() {
        let mut g = graph(
            vec![
                node("gateway", "gateway_radio"),
                node("spare", "gateway_radio"),
                node("t", "compute"),
            ],
            vec![link("t", &["gateway"])],
        );
        let binding = |from: &str| CommandBinding {
            from: from.to_string(),
            sets: "t.setpoint".to_string(),
        };
        g.commands = vec![binding("gateway"), binding("spare")];
        assert!(!g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::BindingTwice { .. })));
        g.commands.push(binding("gateway"));
        let twice: Vec<Problem> = g
            .check()
            .into_iter()
            .filter(|p| matches!(p, Problem::BindingTwice { .. }))
            .collect();
        assert_eq!(
            twice,
            vec![Problem::BindingTwice {
                from: "gateway".into(),
                sets: "t.setpoint".into(),
            }]
        );
        assert!(twice[0].describe().contains("written twice"));
    }

    /// A link from a node to itself is refused.
    #[test]
    fn a_node_may_not_link_to_itself() {
        let g = graph(vec![node("a", "compute")], vec![link("a", &["a"])]);
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::SelfLink { .. })));
    }

    /// A command binding comes from the ground and names an attribute.
    #[test]
    fn a_command_sets_an_attribute_of_a_real_node_from_the_ground() {
        let mut g = graph(
            vec![node("gateway", "gateway_radio"), node("t", "compute")],
            vec![link("t", &["gateway"])],
        );
        // A thermostat, which is what takes a setpoint from the ground.
        g.nodes[1].attributes.clear();
        for (attribute, value) in [
            ("function", "thermostat"),
            ("setpoint", "293.15"),
            ("half_band", "0.5"),
            ("type-in", "kelvin"),
            ("type-out", "boolean"),
        ] {
            g.nodes[1]
                .attributes
                .insert(attribute.to_string(), crate::Scalar::of(value));
        }
        g.commands.push(CommandBinding {
            from: "gateway".to_string(),
            sets: "t.setpoint".to_string(),
        });
        assert_eq!(g.check(), Vec::new());

        // Naming an attribute the node does not take from the ground.
        g.commands[0].sets = "t.type-in".to_string();
        assert!(g.check().iter().any(|p| matches!(
            p,
            Problem::BadNode { why, .. } if why.contains("setpoint and half_band")
        )));

        // Naming no attribute.
        g.commands[0].sets = "t".to_string();
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::NoAttributeNamed { .. })));

        // Naming one too long for a SET_NODE to carry, which the ground could
        // never set.
        g.commands[0].sets =
            format!("t.{}", "s".repeat(crate::ATTRIBUTE_BYTES + 1));
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::AttributeTooLong { .. })));
        g.commands[0].sets =
            format!("t.{}", "s".repeat(crate::ATTRIBUTE_BYTES));
        assert!(!g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::AttributeTooLong { .. })));

        // Naming a node that is not there.
        g.commands[0].sets = "nobody.setpoint".to_string();
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::NoSuchTarget { .. })));

        // Arriving on something that is not a gateway link: commands come from
        // the ground, and a binding on a sensor would be a sensor commanding
        // the vehicle.
        g.commands[0] = CommandBinding {
            from: "t".to_string(),
            sets: "t.setpoint".to_string(),
        };
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::NotAGatewayLink { .. })));
    }

    /// A computation is checked here, where the ground tool can see it.
    #[test]
    fn a_computation_that_cannot_run_is_refused_on_the_ground() {
        let computation = |pairs: &[(&str, &str)]| {
            let mut thermostat = node("thermostat", "compute");
            thermostat.attributes.clear();
            for (attribute, value) in pairs {
                thermostat
                    .attributes
                    .insert(attribute.to_string(), Scalar::of(*value));
            }
            // Through a conversion, so that what arrives is a value: a
            // thermostat reading a sensor's own bytes is refused for that
            // alone, by `units`.
            let mut kelvin = node("k", "compute");
            kelvin.attributes.clear();
            for (attribute, value) in [
                ("function", "to_kelvin"),
                ("type-in", "i16"),
                ("scale", "0.0625"),
                ("offset", "273.15"),
            ] {
                kelvin
                    .attributes
                    .insert(attribute.to_string(), Scalar::of(value));
            }
            let g = graph(
                vec![node("sensor", "i2c"), kelvin, thermostat],
                vec![link("sensor", &["k"]), link("k", &["thermostat"])],
            );
            g.check()
        };

        // A thermostat with no band, which used to pass here and be refused
        // when the vehicle started.
        let problems = computation(&[
            ("function", "thermostat"),
            ("setpoint", "293.15"),
            ("type-in", "kelvin"),
            ("type-out", "u8"),
        ]);
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadCompute { node, why }
                    if node == "thermostat" && why.contains("half_band")
            )),
            "{problems:?}"
        );

        // A program with no deadline.
        let problems = computation(&[
            ("function", "process"),
            ("executable", "/bin/cat"),
            ("type-in", "kelvin"),
            ("type-out", "kelvin"),
        ]);
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadCompute { why, .. } if why.contains("timeout")
            )),
            "{problems:?}"
        );

        // And one that is right, which says nothing.
        let problems = computation(&[
            ("function", "thermostat"),
            ("setpoint", "293.15"),
            ("half_band", "2.0"),
            ("type-in", "kelvin"),
            ("type-out", "u8"),
        ]);
        assert!(
            !problems
                .iter()
                .any(|p| matches!(p, Problem::BadCompute { .. })),
            "{problems:?}"
        );
    }

    /// A vote is over the inputs the links bind, and says which they are.
    ///
    /// The fault this catches has no other symptom: a mean over three sensors
    /// whose third link was deleted has two inputs, each bound exactly once,
    /// and would otherwise quietly become a mean over two.
    #[test]
    fn a_vote_is_over_the_inputs_that_arrive() {
        let voting = |declared: &str, links: Vec<Link>| {
            let mut average = node("average", "compute");
            average.attributes.clear();
            average
                .attributes
                .insert("function".to_string(), Scalar::of("vote"));
            average
                .attributes
                .insert("algorithm".to_string(), Scalar::of("median"));
            average
                .attributes
                .insert("carries".to_string(), Scalar::of("kelvin"));
            average
                .attributes
                .insert("inputs".to_string(), Scalar::of(declared));
            let g = graph(
                vec![
                    node("a", "compute"),
                    node("b", "compute"),
                    node("c", "compute"),
                    average,
                ],
                links,
            );
            g.check()
        };

        let two =
            || vec![link("a", &["average.in0"]), link("b", &["average.in1"])];
        let three = || {
            let mut links = two();
            links.push(link("c", &["average.in2"]));
            links
        };

        // Three declared, two bound.
        let problems = voting("in0,in1,in2", two());
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::VoteInputs { node, declared, bound }
                    if node == "average"
                       && declared.len() == 3 && bound.len() == 2
            )),
            "{problems:?}"
        );

        // Three declared and three bound, under other names: the names have
        // to be the same ones, not merely the same number -- a vote told in1,
        // in2 and in3 and linked in0, in1 and in2 is waiting for a reading
        // nothing delivers.
        let problems = voting("in1,in2,in3", three());
        assert!(
            problems
                .iter()
                .any(|p| matches!(p, Problem::VoteInputs { .. })),
            "{problems:?}"
        );

        // And the three agreeing, which says nothing.
        let problems = voting("in0,in1,in2", three());
        assert!(
            !problems
                .iter()
                .any(|p| matches!(p, Problem::VoteInputs { .. })),
            "{problems:?}"
        );
    }

    /// A terminal named on a computation is not one of its inputs.
    ///
    /// A mean says which inputs it is over and the links say which arrive, and
    /// the two are held against each other. A link that names a *terminal* --
    /// which is what the editor writes when somebody draws a line to the
    /// corner of a computation where what the ground sends arrives -- is not an
    /// input, and counting it as one made a mean over two readings look like a
    /// mean over three things.
    #[test]
    fn a_terminal_on_a_computation_is_not_an_input() {
        let mut average = node("average", "compute");
        average.attributes.clear();
        average
            .attributes
            .insert("function".to_string(), Scalar::of("mean"));
        average
            .attributes
            .insert("inputs".to_string(), Scalar::of("in0,in1"));

        let g = graph(
            vec![
                node("a", "i2c"),
                node("b", "i2c"),
                average,
                node("gateway", "gateway_radio"),
            ],
            vec![
                link("a", &["average.in0"]),
                link("b", &["average.in1"]),
                link("average", &["gateway"]),
                // And the ground reaching it, drawn to the corner where what
                // the ground sends arrives.
                link("gateway.moc-out", &["average.moc-in"]),
            ],
        );
        let problems = g.check();
        assert!(
            !problems
                .iter()
                .any(|p| matches!(p, Problem::VoteInputs { .. })),
            "{problems:?}"
        );
    }

    /// A log says what a log says, and is refused for the rest.
    #[test]
    fn a_log_whose_attributes_are_not_a_logs_is_refused() {
        let mut log = node("hkeeping", "log");
        log.attributes
            .insert("format".to_string(), Scalar::of("compressed"));
        log.attributes
            .insert("directory".to_string(), Scalar::of("/var/log/tcspecial"));

        let g = graph(
            vec![node("sensor", "i2c"), log],
            vec![link("sensor", &["hkeeping"])],
        );
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadLog { node, why }
                    if node == "hkeeping" && why.contains("compressed")
            )),
            "{problems:?}"
        );
    }

    /// A log node whose name is too long to name its files with is an
    /// error, not a warning: tcs-verify fails on it, as tcspecial does.
    #[test]
    fn a_log_whose_name_is_too_long_is_an_error() {
        let mut log = node("housekeeping", "log");
        log.attributes
            .insert("format".to_string(), Scalar::of("variable_simple"));
        log.attributes
            .insert("directory".to_string(), Scalar::of("/var/log/tcspecial"));

        let g = graph(
            vec![node("sensor", "i2c"), log],
            vec![link("sensor", &["housekeeping"])],
        );
        let problems = g.check();
        let too_long = problems
            .iter()
            .find(|p| matches!(p, Problem::LogNameTooLong { .. }))
            .unwrap_or_else(|| panic!("{problems:?}"));
        assert_eq!(too_long.severity(), Severity::Error);
        assert!(
            too_long.describe().contains("\"housekeeping\""),
            "{too_long:?}"
        );
    }

    /// A fixed-length log takes only sources of exactly that length.
    ///
    /// Settled on the ground, which is the point: a log that would have to
    /// refuse a record in flight loses telemetry at the moment telemetry is
    /// worth most.
    #[test]
    fn a_fixed_length_log_takes_only_what_fits() {
        let fixed_log = |format: &str| {
            let mut log = node("hkeeping", "log");
            log.attributes
                .insert("format".to_string(), Scalar::of(format));
            log.attributes.insert(
                "directory".to_string(),
                Scalar::of("/var/log/tcspecial"),
            );
            log
        };
        let sensor = |name: &str, read_size: Option<&str>| {
            let mut sensor = node(name, "i2c");
            if let Some(size) = read_size {
                sensor
                    .attributes
                    .insert("read_size".to_string(), Scalar::of(size));
            }
            sensor
        };

        // Two sensors read in two-byte packets, into a two-byte log: nothing
        // to say.
        let g = graph(
            vec![
                sensor("temp_1", Some("2")),
                sensor("temp_2", Some("2")),
                fixed_log("fixed:2"),
            ],
            vec![link("temp_1", &["hkeeping"]), link("temp_2", &["hkeeping"])],
        );
        assert!(
            !g.check()
                .iter()
                .any(|p| matches!(p, Problem::LogSourceMismatch { .. })),
            "{:?}",
            g.check()
        );

        // One of them read in three, which the log cannot hold: reported on
        // the source, naming both lengths.
        let g = graph(
            vec![
                sensor("temp_1", Some("2")),
                sensor("temp_3", Some("3")),
                fixed_log("fixed:2"),
            ],
            vec![link("temp_1", &["hkeeping"]), link("temp_3", &["hkeeping"])],
        );
        let problems = g.check();
        let mismatches: Vec<&Problem> = problems
            .iter()
            .filter(|p| matches!(p, Problem::LogSourceMismatch { .. }))
            .collect();
        assert_eq!(mismatches.len(), 1, "{problems:?}");
        assert!(matches!(
            mismatches[0],
            Problem::LogSourceMismatch {
                source,
                wanted: 2,
                produces: Some(3),
                ..
            } if source == "temp_3"
        ));
        assert!(
            mismatches[0].describe().contains("3 bytes")
                && mismatches[0].describe().contains("exactly 2"),
            "{}",
            mismatches[0].describe()
        );

        // A source whose length nothing states, which is every computation:
        // refused too, and told why rather than being told a number.
        let g = graph(
            vec![
                node("thermostat", "compute"),
                sensor("temp_1", None),
                fixed_log("fixed:2"),
            ],
            vec![
                link("thermostat", &["hkeeping"]),
                link("temp_1", &["hkeeping"]),
            ],
        );
        let problems = g.check();
        assert_eq!(
            problems
                .iter()
                .filter(|p| matches!(
                    p,
                    Problem::LogSourceMismatch { produces: None, .. }
                ))
                .count(),
            2,
            "{problems:?}"
        );

        // And the two variable formats take all of them: a record of any
        // length fits a log that writes its length beside it.
        for format in ["variable_simple", "variable_ts_rc"] {
            let g = graph(
                vec![
                    node("thermostat", "compute"),
                    sensor("temp_3", Some("3")),
                    fixed_log(format),
                ],
                vec![
                    link("thermostat", &["hkeeping"]),
                    link("temp_3", &["hkeeping"]),
                ],
            );
            assert!(
                !g.check()
                    .iter()
                    .any(|p| matches!(p, Problem::LogSourceMismatch { .. })),
                "{format}: {:?}",
                g.check()
            );
        }
    }

    /// A link end naming a terminal its node does not have is refused.
    ///
    /// The names are the four of them and nothing else -- see
    /// [`crate::graph::terminals`] -- so a link drawn to `gateway.telemetry` is
    /// a link to a terminal nothing will bind, which used to be a configuration
    /// that passed here and delivered nowhere.
    #[test]
    fn a_link_end_names_a_terminal_its_node_has() {
        let g = graph(
            vec![node("a", "i2c"), node("c", "gateway_radio")],
            vec![link("a", &["c.telemetry"])],
        );
        let problems = g.check();
        let why = problems
            .iter()
            .find_map(|p| match p {
                Problem::BadTerminal { why, .. } => Some(why.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{problems:?}"));
        // Saying what it does have, which is the one thing a reader needs.
        assert!(
            why.contains("telemetry") && why.contains("world-in"),
            "{why}"
        );
        // Reported on the node the link leaves, which is where the link is
        // written: a link is an attribute of that node.
        let said = problems
            .iter()
            .find(|p| matches!(p, Problem::BadTerminal { .. }))
            .unwrap();
        assert_eq!(said.about(), About::Node("a".to_string()));

        // A name at the wrong end: the right word, the wrong half of the
        // link, and worth saying in those words rather than as a name nothing
        // knows.
        let g = graph(
            vec![node("a", "i2c"), node("c", "gateway_radio")],
            vec![link("a", &["c.moc-out"])],
        );
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadTerminal { why, .. } if why.contains("leaves")
            )),
            "{problems:?}"
        );

        // And a node with two sources has to be told which. A tee sends what
        // arrives both ways, so an unnamed link out of it could be either,
        // and guessing one would be guessing which stream it carries.
        let g = graph(
            vec![
                node("a", "i2c"),
                node("n", "tee-device"),
                node("c", "gateway_radio"),
            ],
            vec![link("a", &["n"]), link("n", &["c"])],
        );
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadTerminal { why, .. }
                    if why.contains("world-out")
                        && why.contains("moc-out")
            )),
            "{problems:?}"
        );
    }

    /// A framing node is refused where the line of the device sending it
    /// frames splits its reads anywhere but where the frames end, and where
    /// it says what its type does not take; and taken where the line splits
    /// them right.
    #[test]
    fn a_framing_node_needs_its_device_split_where_its_frames_end() {
        // The problems naming the framing node, with the device's line
        // split as `split` says and the node saying `says`.
        let problems = |kind: &str,
                        split: &[(&str, &str)],
                        says: &[(&str, &str)]| {
            let mut modem = node("modem", "serial");
            for (k, v) in [("max_length", "64"), ("read_timeout", "50 ms")]
                .iter()
                .chain(split)
            {
                modem.attributes.insert(k.to_string(), Scalar::of(*v));
            }
            let mut framer = node("f", kind);
            for (k, v) in says {
                framer.attributes.insert(k.to_string(), Scalar::of(*v));
            }
            let g = graph(
                vec![modem, framer, node("c", "gateway_radio")],
                vec![
                    link("modem.world-out", &["f.world-in"]),
                    link("f.world-out", &["c.world-in"]),
                ],
            );
            g.check()
                .into_iter()
                .filter_map(|p| match p {
                    Problem::BadNode { node, why } if node == "f" => Some(why),
                    _ => None,
                })
                .collect::<Vec<String>>()
        };
        let two = [("length_bytes", "2"), ("byte_order", "big")];

        assert_eq!(problems("cobs", &[("terminators", "[00]")], &[]), [""; 0]);
        assert_eq!(problems("cobs", &[], &[]), [""; 0], "a timeout alone");
        let why = problems("cobs", &[("terminators", "\"\\r\\n\"")], &[]);
        assert!(why.iter().any(|w| w.contains("'[00]'")), "{why:?}");
        let why = problems("cobs", &[("length_prefix", "u8")], &[]);
        assert!(why.iter().any(|w| w.contains("length_prefix")), "{why:?}");
        let why =
            problems("cobs", &[("terminators", "[00]")], &[("delimiter", "0")]);
        assert!(why.iter().any(|w| w.contains("\"delimiter\"")), "{why:?}");

        assert_eq!(
            problems("length-framed", &[("length_prefix", "u16be")], &two),
            [""; 0]
        );
        let why =
            problems("length-framed", &[("length_prefix", "u16le")], &two);
        assert!(why.iter().any(|w| w.contains("u16le")), "{why:?}");
        let why = problems("length-framed", &[("terminators", "[0A]")], &two);
        assert!(why.iter().any(|w| w.contains("terminators")), "{why:?}");
        let why = problems("length-framed", &[], &[("length_bytes", "3")]);
        assert!(why.iter().any(|w| w.contains("length_bytes")), "{why:?}");
    }

    /// A link whose ends carry opposite streams is refused.
    ///
    /// One end of it is drawn backwards, and nothing else in the
    /// configuration would show it: the file reads as a link, both nodes
    /// exist, both terminals exist, and in flight it is a device that
    /// answers nothing.
    #[test]
    fn a_link_may_not_carry_two_streams() {
        let g = graph(
            vec![node("n", "tee-gateway"), node("c", "gateway_radio")],
            // A data source at one end and a data sink at the other, so the
            // ends themselves are right -- and the stream is vehicleward
            // where it leaves and groundward where it arrives.
            vec![link("n.moc-out", &["c.world-in"])],
        );
        let problems = g.check();
        let said = problems
            .iter()
            .find(|p| matches!(p, Problem::CrossedStreams { .. }))
            .unwrap_or_else(|| panic!("{problems:?}"));
        assert!(said.describe().contains("backwards"), "{}", said.describe());
    }

    /// A tee takes one stream and sends it on both ways, and a null node takes
    /// one and sends nothing: the four of them, each used.
    ///
    /// A link may not carry one stream into the other -- see
    /// `a_link_may_not_carry_two_streams` -- so a tee is how a datum from the
    /// ground reaches a world-in, or a reading reaches a moc-in, and its
    /// two sources each name the stream they carry.
    #[test]
    fn a_tee_sends_one_stream_both_ways_and_a_null_node_ends_one() {
        let mut sensor = node("a", "i2c");
        // Written to in order to be read, which is what the trigger says.
        sensor
            .attributes
            .insert("trigger".to_string(), Scalar::of("\"go\\n\""));
        let g = graph(
            vec![
                sensor,
                node("readings", "tee-device"),
                node("commands", "tee-gateway"),
                node("heard", "null-device"),
                node("also_heard", "null-device"),
                node("told", "null-gateway"),
                node("c", "gateway_radio"),
            ],
            vec![
                link("a", &["readings"]),
                link("readings.world-out", &["c", "heard"]),
                link("readings.moc-out", &["told"]),
                link("c", &["commands"]),
                link("commands.moc-out", &["a"]),
                link("commands.world-out", &["also_heard"]),
            ],
        );
        let problems = g.check();
        assert!(
            !problems.iter().any(|p| p.severity() == Severity::Error),
            "{problems:?}"
        );

        // A null node has no data source, so nothing may leave one.
        let g = graph(
            vec![node("n", "null-device"), node("c", "gateway_radio")],
            vec![link("n", &["c"])],
        );
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadTerminal { why, .. } if why.contains("no data \
                                                                  source at \
                                                                  all")
            )),
            "{problems:?}"
        );

        // And none of them has anything to be told: an attribute on one is a
        // word nothing reads, most likely left behind by a type that was
        // changed.
        for node_type in
            ["null-gateway", "null-device", "tee-gateway", "tee-device"]
        {
            let mut said_something = node("n", node_type);
            said_something
                .attributes
                .insert("address".to_string(), Scalar::of("0x48"));
            let g = graph(vec![said_something], Vec::new());
            let problems = g.check();
            assert!(
                problems.iter().any(|p| matches!(
                    p,
                    Problem::BadNode { node, why }
                        if node == "n" && why.contains("address")
                )),
                "{node_type}: {problems:?}"
            );
        }
    }

    /// A node of a type that does not exist is an error, and says which types
    /// there are; every type there is passes.
    #[test]
    fn a_type_that_does_not_exist_is_an_error() {
        let g = graph(vec![node("a", "bogus")], Vec::new());
        let problems = g.check();
        let unknown = problems
            .iter()
            .find(|p| matches!(p, Problem::UnknownType { .. }))
            .unwrap_or_else(|| panic!("{problems:?}"));
        assert_eq!(unknown.severity(), Severity::Error);
        assert_eq!(unknown.about(), About::Node("a".to_string()));
        let said = unknown.describe();
        assert!(
            said.contains("\"bogus\"")
                && said.contains("ping")
                && said.contains("i2c"),
            "{said}"
        );

        // Nor is the null node, which the four that replaced it name: which
        // of them a file meant is its author's to say.
        let g = graph(vec![node("a", "null")], Vec::new());
        let problems = g.check();
        let said = problems
            .iter()
            .find(|p| matches!(p, Problem::UnknownType { .. }))
            .unwrap_or_else(|| panic!("{problems:?}"))
            .describe();
        assert!(said.contains("is gone"), "{said}");
        assert!(
            said.contains("null-gateway") && said.contains("tee-device"),
            "{said}"
        );
        // And `type: null` unquoted, which YAML reads as nothing, is told the
        // same; a type that never was is not.
        let said = graph(vec![node("a", "")], Vec::new())
            .check()
            .iter()
            .map(Problem::describe)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(said.contains("is gone"), "{said}");
        assert!(!unknown.describe().contains("is gone"));

        for section in [Section::Gateway, Section::Vehicle, Section::Devices] {
            for node_type in crate::graph::types_in(section) {
                let g = graph(vec![node("a", node_type)], Vec::new());
                assert!(
                    !g.check()
                        .iter()
                        .any(|p| matches!(p, Problem::UnknownType { .. })),
                    "{node_type} is a type"
                );
            }
        }
    }

    /// A ping node hears the ground and answers it, and is told nothing else.
    ///
    /// What the ground sends arrives at its `moc-in` and its answer leaves
    /// by its `world-out`, so it stands between a ground link's two ends.
    #[test]
    fn a_ping_node_answers_the_ground_and_is_told_nothing() {
        let g = graph(
            vec![node("c", "gateway_radio"), node("p", "ping")],
            vec![link("c.moc-out", &["p"]), link("p", &["c"])],
        );
        assert_eq!(g.check(), Vec::new());

        // A sensor's readings are not pings, and a ping node has nowhere for
        // them to arrive.
        let g = graph(
            vec![
                node("a", "i2c"),
                node("c", "gateway_radio"),
                node("p", "ping"),
            ],
            vec![link("a.world-out", &["p.world-in"]), link("p", &["c"])],
        );
        assert_ne!(g.check(), Vec::new());

        // And an attribute on one is a word nothing reads, refused by name.
        let mut said_something = node("p", "ping");
        said_something
            .attributes
            .insert("interval".to_string(), Scalar::of("1 s"));
        let g = graph(
            vec![node("c", "gateway_radio"), said_something],
            vec![link("c.moc-out", &["p"]), link("p", &["c"])],
        );
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadNode { node, why }
                    if node == "p" && why.contains("\"interval\" is not an \
                                                    attribute of a ping node")
            )),
            "{problems:?}"
        );
    }

    /// Every device aboard may report to the one ground link.
    ///
    /// A sink takes one source, and the ground's is the exception the whole
    /// architecture rests on: each device's telemetry arrives at its own
    /// socket, `source_base` plus the device's id, so the ground can tell
    /// apart what a vehicle node could not. Four sensors into one gateway node
    /// is the shipped thermostat.
    #[test]
    fn the_ground_takes_every_device_at_once() {
        let g = graph(
            vec![
                node_at("a", "i2c", 0),
                node_at("b", "i2c", 1),
                node_at("c", "i2c", 2),
                node("gateway", "gateway_radio"),
            ],
            vec![
                link("a", &["gateway"]),
                link("b", &["gateway"]),
                link("c", &["gateway"]),
            ],
        );
        assert_eq!(besides_terminals(g.check()), Vec::new());

        // And a vehicle node's sink is not: two streams into one link, in
        // whatever order they were sent, with nothing to say which was which.
        let g = graph(
            vec![node("a", "i2c"), node("b", "i2c"), node("n", "null-device")],
            vec![link("a", &["n.world-in"]), link("b", &["n.world-in"])],
        );
        let problems = g.check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::InputBoundTwice { node, input }
                    if node == "n" && input == "world-in"
            )),
            "{problems:?}"
        );
    }

    /// A device or a ground link with no link on it at all is refused.
    ///
    /// Either will do -- a device that is only read has a source and no sink,
    /// one that is only driven has a sink and no source -- but neither is a
    /// device the configuration describes and nothing reads or drives.
    #[test]
    fn a_device_and_the_ground_need_a_link() {
        // Reached by a command binding, so the older `Unconnected` rule is
        // satisfied and this one is what is left to catch it: a ground link
        // that commands a computation and carries no telemetry at all.
        let mut g = graph(
            vec![node("gateway", "gateway_radio"), node("t", "compute")],
            Vec::new(),
        );
        g.commands.push(CommandBinding {
            from: "gateway".to_string(),
            sets: "t.setpoint".to_string(),
        });
        let problems = g.check();
        let said = problems
            .iter()
            .find(|p| {
                matches!(
                    p,
                    Problem::NodeOnNoLink { node, .. } if node == "gateway"
                )
            })
            .unwrap_or_else(|| panic!("{problems:?}"));
        assert_eq!(said.about(), About::Node("gateway".to_string()));
        assert!(said.describe().contains("data sink"), "{}", said.describe());

        // A device that is only driven has a sink and nothing else, and is
        // allowed: a heater is a configuration somebody means.
        let g = graph(
            vec![
                node("t", "compute"),
                node("heaters", "gpio_out"),
                node("gateway", "gateway_radio"),
            ],
            vec![link("t", &["heaters"]), link("t", &["gateway"])],
        );
        assert!(
            !g.check()
                .iter()
                .any(|p| matches!(p, Problem::NodeOnNoLink { .. })),
            "{:?}",
            g.check()
        );
    }

    /// Every problem can be shown to a person.
    #[test]
    fn every_problem_describes_itself() {
        let problems = [
            Problem::DuplicateNode { name: "a".into() },
            Problem::DuplicateGroup { name: "g".into() },
            Problem::EmptyGroup { group: "g".into() },
            Problem::NamelessNode,
            Problem::UnknownType {
                node: "a".into(),
                node_type: "bogus".into(),
            },
            Problem::NoSuchNode {
                from: "a".into(),
                link: "\"a\" to \"b\"".into(),
                missing: "b".into(),
            },
            Problem::SelfLink { node: "a".into() },
            Problem::NoSuchGroup {
                node: "a".into(),
                group: "g".into(),
            },
            Problem::BadInterval {
                group: "g".into(),
                why: "no unit".into(),
            },
            Problem::IntervalInAGroup {
                node: "a".into(),
                group: "g".into(),
                attribute: "interval",
            },
            Problem::ReadDelayWithoutTrigger { node: "a".into() },
            Problem::RateOnASender {
                node: "a".into(),
                node_type: "network".into(),
            },
            Problem::NoPollingInterval {
                node: "a".into(),
                why: Polled::Asked,
            },
            Problem::InputBoundTwice {
                node: "m".into(),
                input: "in0".into(),
            },
            Problem::BadTerminal {
                from: "a".into(),
                link: "\"a\" to \"c.telemetry\"".into(),
                why: "a gateway node has no data sink called \"telemetry\""
                    .into(),
            },
            Problem::CrossedStreams {
                from: "n".into(),
                link: "\"n\" to \"c\"".into(),
                leaves: "world-out".into(),
                arrives: "moc-out".into(),
            },
            Problem::DuplicateLink {
                from: "a".into(),
                to: "c".into(),
            },
            Problem::NodeOnNoLink {
                node: "a".into(),
                node_type: "i2c".into(),
            },
            Problem::NoSuchTarget { sets: "x.y".into() },
            Problem::NoAttributeNamed { sets: "x".into() },
            Problem::NotAGatewayLink { from: "a".into() },
            Problem::BindingTwice {
                from: "a".into(),
                sets: "b.c".into(),
            },
            Problem::Unconnected { node: "a".into() },
            Problem::BadCompute {
                node: "c".into(),
                why: "\"c\" (mean): inputs is not set".into(),
            },
            Problem::VoteInputs {
                node: "c".into(),
                declared: vec!["in0".into(), "in1".into(), "in2".into()],
                bound: vec!["in0".into()],
            },
            Problem::VoteInputs {
                node: "c".into(),
                declared: vec!["in0".into()],
                bound: vec![],
            },
            Problem::BadLog {
                node: "l".into(),
                why: "format: \"compressed\" is not a format a log knows"
                    .into(),
            },
            Problem::LogSourceMismatch {
                log: "l".into(),
                source: "s".into(),
                wanted: 2,
                produces: Some(3),
            },
            Problem::LogSourceMismatch {
                log: "l".into(),
                source: "s".into(),
                wanted: 2,
                produces: None,
            },
        ];
        for problem in problems {
            assert!(!problem.describe().is_empty(), "{problem:?} says nothing");
        }
    }

    /// An init on a datagram device that speaks first is refused: as the
    /// node opens nothing has arrived from it, so there is nowhere to write
    /// the init. One that is only driven, or is asked, is reached at its
    /// address, and takes one.
    #[test]
    fn an_init_needs_somewhere_to_go_as_the_node_opens() {
        let with = |links: Vec<Link>| {
            let mut graph = graph(
                vec![node("valve", "network"), node("decide", "compute")],
                links,
            );
            for (attribute, value) in [
                ("protocol", "udp"),
                ("address", "127.0.0.1:6200"),
                ("init", "\"0\""),
            ] {
                graph.nodes[0]
                    .attributes
                    .insert(attribute.to_string(), Scalar::of(value));
            }
            graph
                .check()
                .into_iter()
                .filter(|problem| {
                    matches!(problem, Problem::InitBeforeItSpeaks { .. })
                })
                .collect::<Vec<_>>()
        };
        let link = |from: &str, to: &str| Link {
            from: from.to_string(),
            to: Destinations::of(vec![to.to_string()]),
            comment: None,
        };

        let said = with(vec![link("valve", "decide")]);
        assert_eq!(said.len(), 1, "{said:?}");
        let described = said[0].describe();
        assert!(
            described.contains("valve") && described.contains("udp"),
            "{described}"
        );

        assert!(
            with(vec![link("decide", "valve")]).is_empty(),
            "a driven datagram device is told where it is"
        );

        let mut asked = graph(
            vec![node("valve", "network"), node("decide", "compute")],
            vec![link("valve", "decide")],
        );
        for (attribute, value) in [
            ("protocol", "udp"),
            ("address", "127.0.0.1:6200"),
            ("init", "\"0\""),
            ("trigger", "\"READ\""),
        ] {
            asked.nodes[0]
                .attributes
                .insert(attribute.to_string(), Scalar::of(value));
        }
        assert!(
            !asked.check().iter().any(|problem| matches!(
                problem,
                Problem::InitBeforeItSpeaks { .. }
            )),
            "a datagram device that is asked is reached at its address"
        );
    }

    /// Where a device sends from is said of one that speaks first, and is
    /// refused on one that is asked or only driven, where nothing would read
    /// it.
    #[test]
    fn sends_from_is_for_a_device_that_speaks_first() {
        let link = |from: &str, to: &str| Link {
            from: from.to_string(),
            to: Destinations::of(vec![to.to_string()]),
            comment: None,
        };
        let said = |extra: &[(&str, &str)], links: Vec<Link>| {
            let mut graph = graph(
                vec![node("sensor", "network"), node("decide", "compute")],
                links,
            );
            for (attribute, value) in [
                ("protocol", "udp"),
                ("address", "127.0.0.1:6200"),
                ("sends_from", "127.0.0.1:6201"),
            ]
            .iter()
            .chain(extra)
            {
                graph.nodes[0]
                    .attributes
                    .insert(attribute.to_string(), Scalar::of(*value));
            }
            graph
                .check()
                .into_iter()
                .filter(|problem| {
                    matches!(problem, Problem::SendsFromSpokenTo { .. })
                })
                .collect::<Vec<_>>()
        };

        assert!(
            said(&[], vec![link("sensor", "decide")]).is_empty(),
            "a device that speaks first says where it sends from"
        );

        let asked =
            said(&[("trigger", "\"READ\"")], vec![link("sensor", "decide")]);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].describe().contains("trigger"), "{:?}", asked[0]);

        assert!(
            said(&[], vec![]).is_empty(),
            "a device with no line is reported as that, not as driven"
        );

        let driven = said(&[], vec![link("decide", "sensor")]);
        assert_eq!(driven.len(), 1, "{driven:?}");
        assert!(driven[0].describe().contains("driven"), "{:?}", driven[0]);
    }

    /// The warnings for unlinked terminals in a graph's problems, as the
    /// node and the terminal each is about.
    ///
    /// # Arguments
    ///
    /// * `g` - The graph checked.
    ///
    /// # Returns
    ///
    /// Each warning's node and terminal, in the order the check gives them.
    fn unlinked(g: &Graph) -> Vec<(String, String)> {
        g.check()
            .into_iter()
            .filter_map(|p| match p {
                Problem::UnlinkedTerminal { node, terminal } => {
                    Some((node, terminal))
                }
                _ => None,
            })
            .collect()
    }

    /// The pair, for comparing with what [`unlinked`] gives.
    ///
    /// # Arguments
    ///
    /// * `node`     - The node's name.
    /// * `terminal` - The terminal's name.
    ///
    /// # Returns
    ///
    /// The two, owned.
    fn at(node: &str, terminal: &str) -> (String, String) {
        (node.to_string(), terminal.to_string())
    }

    /// Every terminal nothing is linked to is warned about, naming the node
    /// and the terminal and both ways to settle it; and the warning neither
    /// refuses the configuration here nor aboard.
    #[test]
    fn a_terminal_nothing_is_linked_to_is_warned_about() {
        let g = graph(
            vec![node("a", "i2c"), node("c", "gateway_radio")],
            vec![link("a", &["c"])],
        );
        assert_eq!(unlinked(&g), vec![at("a", "moc-in"), at("c", "moc-out")]);
        let warning = g
            .check()
            .into_iter()
            .find(|p| matches!(p, Problem::UnlinkedTerminal { .. }))
            .expect("a warning");
        assert_eq!(warning.severity(), Severity::Warning);
        assert!(!warning.refused_aboard());
        assert_eq!(warning.about(), About::Node("a".to_string()));
        let said = warning.describe();
        assert!(said.contains("\"a\""), "{said}");
        assert!(said.contains("moc-in-optional: true"), "{said}");
        assert!(said.contains("draw the link"), "{said}");
    }

    /// A terminal marked optional is not warned about, and a mark of `false`
    /// is the same as none.
    #[test]
    fn a_terminal_marked_optional_is_not_warned_about() {
        let mut sensor = node("a", "i2c");
        sensor
            .attributes
            .insert("moc-in-optional".into(), Scalar::of("true"));
        let mut ground = node("c", "gateway_radio");
        ground
            .attributes
            .insert("moc-out-optional".into(), Scalar::of("false"));
        let g = graph(vec![sensor, ground], vec![link("a", &["c"])]);
        assert_eq!(unlinked(&g), vec![at("c", "moc-out")]);
        assert_eq!(besides_terminals(g.check()), Vec::new());
    }

    /// A command binding uses the gateway's moc-out and the moc-in of the
    /// node it sets, a link the `commands` section describes; and a device
    /// reporting over the section's device telemetry uses its world-out.
    #[test]
    fn a_binding_and_device_telemetry_use_their_terminals() {
        let mut g = graph(
            vec![node("a", "i2c"), node("c", "gateway_radio")],
            vec![link("a", &["c"])],
        );
        g.commands.push(CommandBinding {
            from: "c".to_string(),
            sets: "a.address".to_string(),
        });
        let found = unlinked(&g);
        assert!(!found.contains(&at("c", "moc-out")), "{found:?}");
        assert!(!found.contains(&at("a", "moc-in")), "{found:?}");

        // A sensor drawn to nothing reports over device telemetry, and only
        // its moc-in is left.
        let g = graph(vec![node("s", "i2c")], Vec::new());
        assert_eq!(unlinked(&g), vec![at("s", "moc-in")]);
    }

    /// A node with no link at all is warned about once, as a whole, and not
    /// again for each terminal; and one whose every terminal is optional is
    /// not warned about at all.
    #[test]
    fn a_node_with_nothing_linked_is_warned_about_once() {
        let g = graph(vec![node("lonely", "null-device")], Vec::new());
        assert_eq!(unlinked(&g), Vec::new());
        assert!(g
            .check()
            .iter()
            .any(|p| matches!(p, Problem::Unconnected { .. })));

        let mut marked = node("lonely", "null-device");
        marked
            .attributes
            .insert("world-in-optional".into(), Scalar::of("true"));
        let g = graph(vec![marked], Vec::new());
        assert_eq!(besides_terminals(g.check()), Vec::new());
    }

    /// A rectangular wave's moc-out is always optional: one not linked to
    /// anything is not warned about, and a mark on it is refused as saying
    /// nothing, as is one on the world-out it does not have.
    #[test]
    fn a_rectangular_wave_needs_nothing_linked() {
        let wave = |marked: Option<&str>| {
            let mut wave = node("w", "compute");
            wave.attributes.clear();
            for (name, value) in [
                ("function", "rectangular_wave"),
                ("type-out", "u8"),
                ("high_state", "1"),
                ("low_state", "0"),
                ("period", "1 s"),
                ("duty_factor", "50 %"),
            ] {
                wave.attributes.insert(name.into(), Scalar::of(value));
            }
            if let Some(mark) = marked {
                wave.attributes.insert(mark.into(), Scalar::of("true"));
            }
            wave
        };
        let g = graph(vec![wave(None)], Vec::new());
        assert_eq!(g.check(), Vec::new());

        let problems =
            graph(vec![wave(Some("moc-out-optional"))], Vec::new()).check();
        assert!(
            problems.iter().any(|p| matches!(
                p,
                Problem::BadNode { why, .. } if why.contains("always optional")
            )),
            "{problems:?}"
        );
        let problems =
            graph(vec![wave(Some("world-out-optional"))], Vec::new()).check();
        assert!(!problems.is_empty(), "a mark on no terminal is refused");
    }

    /// A rate that is not a length of time is refused, naming the node and
    /// the attribute, rather than taken as no rate and the node
    /// never polled.
    #[test]
    fn a_rate_that_is_not_a_length_of_time_is_refused() {
        for value in ["100ms", "often", "1 m"] {
            let mut n = node("n", "i2c");
            n.attributes
                .insert("polling_interval".into(), Scalar::of(value));
            let problems = graph(vec![n], Vec::new()).check();
            assert!(
                problems.iter().any(|p| matches!(
                    p,
                    Problem::BadNode { why, .. }
                        if why.contains("polling_interval:")
                )),
                "{value} passed: {problems:?}"
            );
        }
        let mut n = node("n", "i2c");
        n.attributes
            .insert("polling_interval".into(), Scalar::of("100 ms"));
        let problems = graph(vec![n], Vec::new()).check();
        assert!(
            !problems.iter().any(|p| matches!(
                p,
                Problem::BadNode { why, .. } if why.contains("polling_interval")
            )),
            "{problems:?}"
        );
    }

    /// A mark is true or false, names a terminal the node has, and is not
    /// written on a node whose terminals are its own rules' business.
    #[test]
    fn a_mark_that_marks_nothing_is_refused() {
        let refused = |node_type: &str, mark: &str, value: &str| {
            let mut n = node("n", node_type);
            n.attributes.insert(mark.into(), Scalar::of(value));
            let problems = graph(vec![n], Vec::new()).check();
            problems.into_iter().find_map(|p| match p {
                Problem::BadNode { why, .. } if why.contains(mark) => Some(why),
                _ => None,
            })
        };
        let why = refused("i2c", "moc-in-optional", "yes").expect("refused");
        assert!(why.contains("true or false"), "{why}");
        let why = refused("i2c", "world-in-optional", "true").expect("refused");
        assert!(why.contains("has no world-in"), "{why}");
        let why =
            refused("compute", "world-out-optional", "true").expect("refused");
        assert!(why.contains("own rules"), "{why}");
        assert_eq!(refused("i2c", "moc-in-optional", "true"), None);
    }
}
