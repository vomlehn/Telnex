//! What a link may be attached to: a node's data sinks and data sources.
//!
//! A link joins one node's data source to another's data sink. Each end has a
//! name, and the name says two things about the data and nothing about what is
//! at the other end: whose it is, and whether it arrives here or leaves.
//! `device-` is a device's own data, on its way to the ground; `gateway-` is
//! what the ground sends, on its way to a device. `-in` is where it arrives
//! and `-out` is where it leaves -- so every `-out` is a data source and every
//! `-in` a data sink, which is the whole of the rule a reader has to remember.
//!
//! So one stream is named twice -- `world-out` where it leaves a node and
//! `world-in` where it arrives at the next -- and the two words are a
//! sentence about the same bytes read from either end.
//!
//! Two streams, and every terminal belongs to one of them:
//!
//! | stream      | leaves at     | arrives at   |
//! |-------------|---------------|--------------|
//! | groundward  | `world-out` | `world-in` |
//! | vehicleward | `moc-out`     | `moc-in`     |
//!
//! Groundward is a device's readings on their way to the ground, which is why
//! those two are the `device-` pair; vehicleward is what the ground sends
//! back -- a command, a trigger, a setpoint -- which is the `gateway-` pair.
//!
//! # Which types this knows
//!
//! The types whose terminals are fixed: a device kind, a `gateway`, the two
//! `null-` and two `tee-` vehicle nodes, the `ping` vehicle node, and the
//! five app node types. A computation's sinks are the inputs it declares and a
//! log's are whatever is written to it, so their terminals are their own rules'
//! business -- see [`crate::graph::check`] -- and [`terminals_of`] says so by
//! answering `None`.

use crate::node::vehicle::compute::rectangular_wave;

/// Which way the data on a terminal is travelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// A device's readings, on their way to the ground.
    Groundward,
    /// What the ground sends back: a command, a trigger, a setpoint.
    Vehicleward,
}

impl Stream {
    /// Names this stream as a complaint calls it.
    ///
    /// # Returns
    ///
    /// `groundward` or `vehicleward`.
    pub fn label(self) -> &'static str {
        match self {
            Stream::Groundward => "groundward",
            Stream::Vehicleward => "vehicleward",
        }
    }
}

/// The four terminal names, and what each one is.
///
/// One table, because the name, the end it belongs at and the stream it
/// carries are one fact about it: three tables would be three places for the
/// `world-out` row to be got wrong in.
const KNOWN: &[(&str, bool, Stream)] = &[
    // name, whether it is a sink, which stream.
    ("world-out", false, Stream::Groundward),
    ("world-in", true, Stream::Groundward),
    ("moc-out", false, Stream::Vehicleward),
    ("moc-in", true, Stream::Vehicleward),
];

/// Finds which stream a terminal carries, and whether it is a sink.
///
/// # Arguments
///
/// * `terminal` - The terminal's name.
///
/// # Returns
///
/// Whether it is a sink, and its stream. `None` for a name that is not one of
/// the four -- a computation's `in0`, for instance, which is a sink its own
/// rules know about.
pub fn stream_of(terminal: &str) -> Option<(bool, Stream)> {
    KNOWN
        .iter()
        .find(|(name, _, _)| *name == terminal)
        .map(|(_, sink, stream)| (*sink, *stream))
}

/// Gives the table's own name for a terminal, so that what holds a set of
/// them can borrow it rather than keep a copy.
///
/// # Arguments
///
/// * `terminal` - The terminal's name.
///
/// # Returns
///
/// The same name, from the table; a name not one of the four, which a node
/// whose terminals are fixed never answers, as the empty string, which
/// matches none of them.
pub fn named(terminal: &str) -> &'static str {
    KNOWN
        .iter()
        .find(|(name, _, _)| *name == terminal)
        .map_or("", |(name, _, _)| *name)
}

/// Finds the terminal at the other end of this one's stream.
///
/// The pairing, as four sentences: a `world-out` may only be linked to a
/// `world-in`, a `world-in` only to a `world-out`, a `moc-out` only
/// to a `moc-in`, and a `moc-in` only to a `moc-out`. Which is one
/// sentence twice over -- a stream leaves at one terminal and arrives at the
/// other -- and that is why it is derived from `KNOWN` rather than written
/// out again: the two halves of the table cannot drift apart.
///
/// # Arguments
///
/// * `terminal` - The terminal's name.
///
/// # Returns
///
/// The other end's name. `None` for a name that is not one of the four,
/// which is a computation's own input: what may be linked to one of those is
/// the computation's business.
pub fn answers(terminal: &str) -> Option<&'static str> {
    let (sink, stream) = stream_of(terminal)?;
    KNOWN
        .iter()
        .find(|(_, theirs, carries)| *carries == stream && *theirs != sink)
        .map(|(name, _, _)| *name)
}

/// Whether a link may leave by one terminal and arrive at the other.
///
/// Both ends of one stream, the source end and the sink end. Used by the
/// checking, which refuses a configuration that says otherwise, and by the
/// editor, which will not draw one in the first place: a gesture that cannot
/// make a bad link is better than a bad link reported after the fact.
pub fn pairs_with(leaves: &str, arrives: &str) -> bool {
    answers(leaves) == Some(arrives)
        && stream_of(leaves).is_some_and(|(sink, _)| !sink)
}

/// A node type's data sinks and data sources, by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Terminals {
    /// Where data arrives. A sink is either absent -- nothing linked to it --
    /// or linked to exactly one source: two sources into one sink would be two
    /// streams interleaved, and nothing downstream could tell them apart.
    /// Unless [`merges`](Terminals::merges).
    pub sinks: &'static [&'static str],
    /// Where data leaves. A source is either absent or linked to one sink or
    /// several: one reading reaching the ground and an on-board computation at
    /// once is the ordinary case.
    pub sources: &'static [&'static str],
    /// Whether a sink of this type takes more than one source.
    ///
    /// The ground does, and it is the only one that does. A sink is held to
    /// one source because two would interleave two streams that nothing
    /// downstream could tell apart -- but the ground can tell them apart: each
    /// device's telemetry arrives at its own socket, `source_base` plus the
    /// device's id (see [`crate::types::HostPort::at`]), and the id is what
    /// says which panel a datagram belongs on. So every device aboard
    /// reporting to one gateway node is the ordinary shape of a configuration,
    /// and it is what the shipped examples are.
    ///
    /// A vehicle node is not the ground and does not merge: two streams into
    /// one of its sinks arrive on one link, in whatever order they were sent,
    /// with nothing to say which was which.
    pub merges: bool,
}

impl Terminals {
    /// Finds the one terminal of this kind, where there is exactly one.
    ///
    /// What a link end that names no terminal means. A node with one sink and
    /// one source needs no names in the file -- `{ from: temp_1, to: gateway }`
    /// is unambiguous -- and one with two of either has to be told which.
    ///
    /// # Arguments
    ///
    /// * `of` - The type's sinks, or its sources.
    ///
    /// # Returns
    ///
    /// The terminal, or `None` where there are none or several.
    fn only(of: &'static [&'static str]) -> Option<&'static str> {
        match of {
            [one] => Some(one),
            _ => None,
        }
    }
}

/// Gives the sinks and sources of a node type, where they are fixed.
///
/// # Arguments
///
/// * `node_type` - The node's `type`.
///
/// # Returns
///
/// The type's terminals. `None` where they are not fixed: a computation's
/// sinks are the inputs it declares and a log's are whatever is written to
/// it, so there is no table to give.
pub fn terminals_of(node_type: &str) -> Option<Terminals> {
    const DEVICE: Terminals = Terminals {
        // A device receives what asks it for a reading -- a trigger, a
        // command, a byte written to a line -- and sends what it read.
        sinks: &["moc-in"],
        sources: &["world-out"],
        merges: false,
    };
    const GATEWAY: Terminals = Terminals {
        // And the ground is the other end of both: it receives the readings
        // and sends what asks for them.
        sinks: &["world-in"],
        sources: &["moc-out"],
        // Every device's telemetry arrives here, told apart by the device
        // id its socket carries: see the field.
        merges: true,
    };
    // The simplest vehicle nodes: one stream arrives, and it goes nowhere or
    // everywhere. Each takes one stream and no other, so that what arrives
    // at one is never two streams interleaved: a node that took both and
    // passed both on would hand a command to the ground and a reading to a
    // device, and nothing downstream could tell which it had been given.
    const NULL_GATEWAY: Terminals = Terminals {
        // What the ground sends, taken and dropped.
        sinks: &["moc-in"],
        sources: &[],
        merges: false,
    };
    const NULL_DEVICE: Terminals = Terminals {
        // A device's readings, taken and dropped.
        sinks: &["world-in"],
        sources: &[],
        merges: false,
    };
    const TEE_GATEWAY: Terminals = Terminals {
        // What the ground sends, passed on as it was going and copied the
        // other way: a link cannot carry one stream into the other, so this
        // is the node that does. See `crate::graph::check`'s CrossedStreams.
        sinks: &["moc-in"],
        sources: &["moc-out", "world-out"],
        merges: false,
    };
    const TEE_DEVICE: Terminals = Terminals {
        // And the mirror of it: a device's readings, passed on groundward
        // and copied vehicleward.
        sinks: &["world-in"],
        sources: &["world-out", "moc-out"],
        merges: false,
    };

    // An app node is a program run with one or both of two file interfaces,
    // and its terminals are which of them it has: see `crate::node::app`. The
    // pairing is the point -- on the interface where it reads device data it
    // writes gateway data -- so the terminals of the first kind are the ground
    // link's, and of the second a device's.
    const APP_DEVICE: Terminals = Terminals {
        // Device data read, gateway data written: it takes what travels
        // groundward and answers with what travels vehicleward.
        sinks: &["world-in"],
        sources: &["moc-out"],
        // One source into it, for the reason a vehicle node has one: a packet
        // carries no word for which node it came from, so two sources would be
        // two streams the program could not tell apart. The ground merges
        // because a device id is in the socket it arrives on.
        merges: false,
    };
    const APP_GATEWAY: Terminals = Terminals {
        // And the mirror of it: gateway data read, device data written.
        sinks: &["moc-in"],
        sources: &["world-out"],
        merges: false,
    };
    const APP_ALL: Terminals = Terminals {
        // Both interfaces, so all four terminals: the one type with them all,
        // each stream passing through it on its own interface.
        sinks: &["world-in", "moc-in"],
        sources: &["world-out", "moc-out"],
        merges: false,
    };
    const APP_PL: Terminals = Terminals {
        // A device that is a program and is never asked: its readings leave
        // and nothing arrives. The one type in this table with no sink at all,
        // which is the whole of what tells it from the device below: a link
        // into it would be a datum written to a program that does not read.
        sinks: &[],
        sources: &["world-out"],
        merges: false,
    };

    const EVDEV: Terminals = Terminals {
        // A hand controller's axes, read and never written or asked: its
        // readings leave groundward and nothing arrives, which is an
        // app_dev's shape. A link into it would be a datum written to a
        // stick, which has nowhere to go: refused here rather than in
        // flight.
        sinks: &[],
        sources: &["world-out"],
        merges: false,
    };

    const GPIO_IN: Terminals = Terminals {
        // Lines watched: what they say is world data, leaving groundward,
        // and what arrives asks them for it -- world data too, which is why
        // the way in is world-in and not a device's moc-in.
        sinks: &["world-in"],
        sources: &["world-out"],
        merges: false,
    };
    const GPIO_OUT: Terminals = Terminals {
        // Lines driven: what drives them is moc data, and what they were
        // driven to goes on the same way, to whatever they drive.
        sinks: &["moc-in"],
        sources: &["moc-out"],
        merges: false,
    };

    const GPIO_INOUT: Terminals = Terminals {
        // Lines driven as a gpio_out's are, and reported: the last value
        // they were told goes out groundward on a beat as well. Nothing
        // arrives as world data, there being nothing watched to ask.
        sinks: &["moc-in"],
        sources: &["world-out", "moc-out"],
        merges: false,
    };

    match node_type {
        "i2c" | "spi" | "i2c_tmass" | "spi_tmass" | "serial" | "hdlc"
        | "can" | "iio" | "rpmsg" | "usb" | "network" | "device-file" => {
            Some(DEVICE)
        }
        // A clock read and never set has the same shape, and so does a
        // camera, only captured from.
        "evdev" | "phc" | "v4l2" => Some(EVDEV),
        "gpio_in" => Some(GPIO_IN),
        "gpio_out" => Some(GPIO_OUT),
        "gpio_inout" => Some(GPIO_INOUT),
        gateway if crate::gateway::is_gateway(gateway) => Some(GATEWAY),
        "null-gateway" => Some(NULL_GATEWAY),
        "null-device" => Some(NULL_DEVICE),
        "tee-gateway" => Some(TEE_GATEWAY),
        "tee-device" => Some(TEE_DEVICE),
        "app_device_veh" => Some(APP_DEVICE),
        // A node that answers the ground's pings takes what the ground sends
        // and sends its answer groundward, which is an `app_gateway_veh`'s
        // shape: the same table, because it is the same fact. See
        // `crate::node::vehicle::ping`.
        "app_gateway_veh" | "ping" => Some(APP_GATEWAY),
        // A framing node takes frames from a device at its world-in and
        // sends what they framed on from its world-out, and frames what
        // arrives at its moc-in for the device, from its moc-out: both
        // streams through it, each its own way, which is an
        // `app_all_veh`'s shape. See `crate::node::vehicle::cobs` and
        // `crate::node::vehicle::length_framed`.
        "app_all_veh" | "cobs" | "length-framed" => Some(APP_ALL),
        "app_dev" => Some(APP_PL),
        // A device that is a program and is asked, which is a device: the
        // same table rather than a copy of it, because the two are the same
        // fact about the same shape.
        "app_all_dev" => Some(DEVICE),
        _ => None,
    }
}

/// Gives the sinks and sources of a node, where they are fixed: its type's,
/// or for a computation whose function fixes them, the function's.
///
/// A computation's terminals are its own business as a rule, the inputs it
/// declares; a rectangular wave is the exception, a function generator that
/// takes nothing and sends by `moc-out` alone, to drive a device as a command
/// would: a line drawn to it, or from a terminal it does not have, is refused
/// where it is written.
///
/// # Arguments
///
/// * `node_type` - The node's `type`.
/// * `function`  - Its `function`, for a computation, and `None` otherwise.
///
/// # Returns
///
/// The node's terminals, or `None` where they are not fixed.
pub fn terminals_for(
    node_type: &str,
    function: Option<&str>,
) -> Option<Terminals> {
    const RECTANGULAR_WAVE: Terminals = Terminals {
        sinks: &[],
        sources: &["moc-out"],
        merges: false,
    };
    match (node_type, function) {
        ("compute", Some(wave)) if wave == rectangular_wave::FUNCTION => {
            Some(RECTANGULAR_WAVE)
        }
        _ => terminals_of(node_type),
    }
}

/// Gives a node's function, where it is a computation that names one: what
/// [`terminals_for`] is told besides the type.
///
/// # Arguments
///
/// * `node` - The node as the configuration describes it.
///
/// # Returns
///
/// Its `function`, or `None`.
pub fn function_of(node: &super::Node) -> Option<&str> {
    if node.node_type != "compute" {
        return None;
    }
    node.attributes.get("function").map(|f| f.as_str())
}

/// Whether a sink of this type takes more than one source.
///
/// The ground does and nothing else does: see [`Terminals::merges`]. A type
/// whose terminals are its own business answers `false`, which is the rule a
/// computation's inputs are held to already -- a mean over one reading and
/// itself is the fault [`crate::graph::check::Problem::InputBoundTwice`]
/// exists for.
pub fn merges(node_type: &str) -> bool {
    terminals_of(node_type).is_some_and(|terminals| terminals.merges)
}

/// Finds which terminal a link end means, and what is wrong with it if
/// anything.
///
/// A node whose terminals are fixed is held to them: a name it does not have is
/// refused, a sink named where a source belongs is refused, and an end that
/// names nothing is refused where the type has more than one terminal to
/// choose between. A type whose terminals are its own business answers
/// whatever was written, for its own rules to judge.
///
/// # Arguments
///
/// * `node_type` - The `type` of the node at this end.
/// * `function`  - Its `function`, for a computation: see
///                 [`terminals_for`].
/// * `named`     - What the file wrote after the dot, where it wrote one.
/// * `sink`      - Which end of the link this is: `true` for where the data
///                 arrives, `false` for where it leaves.
///
/// # Returns
///
/// The terminal's name, or for a type whose terminals are its own business,
/// whatever was written.
///
/// # Errors
///
/// A message for a name the type does not have, a terminal of the other
/// end's kind, and an end naming nothing where the type has no terminal or
/// several.
pub fn terminal_at(
    node_type: &str,
    function: Option<&str>,
    named: Option<&str>,
    sink: bool,
) -> Result<Option<String>, String> {
    let Some(terminals) = terminals_for(node_type, function) else {
        return Ok(named.map(str::to_string));
    };
    // What the complaints call it: a rectangular wave by its function, its
    // terminals being the function's rather than the type's.
    let node_type = match (terminals_of(node_type), function) {
        (None, Some(function)) => function,
        _ => node_type,
    };
    let (ours, theirs, which) = if sink {
        (terminals.sinks, terminals.sources, "data sink")
    } else {
        (terminals.sources, terminals.sinks, "data source")
    };

    match named {
        Some(named) if ours.contains(&named) => Ok(Some(named.to_string())),
        // Named, and it is the type's other kind of terminal: said as the
        // mistake it is rather than as a name nothing knows, because the name
        // is right and the end is wrong.
        Some(named) if theirs.contains(&named) => Err(format!(
            "\"{named}\" is not a {which} of a {node_type} node -- it is where \
             data {}, and this is the end where it {}",
            if sink { "leaves" } else { "arrives" },
            if sink { "arrives" } else { "leaves" }
        )),
        // None at all, which is not a link that failed to say which: it is
        // a link that cannot be made. An `app_dev` is a device nothing asks,
        // and a rectangular wave a function generator, so nothing may arrive
        // at either, and a complaint asking which of no terminals was meant
        // would send a reader looking for a name to write.
        _ if ours.is_empty() => Err(format!(
            "a {node_type} node has no {which} at all, so nothing may be \
             linked to it there"
        )),
        Some(named) => Err(format!(
            "a {node_type} node has no {which} called \"{named}\". Its \
             {which}s are {}",
            said(ours)
        )),
        // Nothing named, which is every link in a file written before there
        // were names for these: one terminal needs no naming.
        None => match Terminals::only(ours) {
            Some(only) => Ok(Some(only.to_string())),
            None => Err(format!(
                "a {node_type} node has {} {which}s, so a link has to say \
                 which of them: {}",
                ours.len(),
                said(ours)
            )),
        },
    }
}

/// The attributes that mark a terminal optional, each with its terminal.
///
/// A terminal left unlinked is a warning unless the node says it is meant
/// to be: a sensor that is only read leaves its `moc-in` free, and a heater
/// that is only driven its `world-out`. Said on the node, in the
/// configuration, so that it is in both spellings and compared between them,
/// and what a node is meant to leave unused is said once, where a reader
/// finds it, rather than guessed at by every tool.
pub const OPTIONAL_MARKS: [(&str, &str); 4] = [
    ("world-in-optional", "world-in"),
    ("world-out-optional", "world-out"),
    ("moc-in-optional", "moc-in"),
    ("moc-out-optional", "moc-out"),
];

/// Whether an attribute is a mark saying a terminal may be left unlinked.
///
/// Asked by every node type's list of what it takes, so that each takes the
/// marks without listing them: what a mark may say is judged here, by
/// [`mark_problems`], once for every type.
///
/// # Arguments
///
/// * `attribute` - The attribute's name, as the file wrote it.
///
/// # Returns
///
/// True for `world-in-optional` and its three companions.
pub fn is_optional_mark(attribute: &str) -> bool {
    OPTIONAL_MARKS.iter().any(|(mark, _)| *mark == attribute)
}

/// Whether a terminal is optional whatever the node says.
///
/// A rectangular wave's one terminal, `moc-out`: a function generator drawn
/// and not yet wired to anything is a test signal nobody is using, which is
/// not a mistake worth a warning.
///
/// # Arguments
///
/// * `node_type` - The node's `type`.
/// * `function`  - Its `function`, for a computation.
/// * `terminal`  - The terminal's name.
///
/// # Returns
///
/// True where the terminal needs no mark to be left unlinked.
pub fn always_optional(
    node_type: &str,
    function: Option<&str>,
    terminal: &str,
) -> bool {
    node_type == "compute"
        && function == Some(rectangular_wave::FUNCTION)
        && terminal == "moc-out"
}

/// Whether a node means one of its terminals to be left unlinked.
///
/// # Arguments
///
/// * `node`     - The node as the configuration describes it.
/// * `terminal` - The terminal's name.
///
/// # Returns
///
/// True where the terminal is always optional or the node marks it
/// `true`.
pub fn is_optional(node: &super::Node, terminal: &str) -> bool {
    always_optional(&node.node_type, function_of(node), terminal)
        || OPTIONAL_MARKS
            .iter()
            .filter(|(_, marked)| *marked == terminal)
            .any(|(mark, _)| {
                node.attributes
                    .get(*mark)
                    .is_some_and(|said| said.as_str().trim() == "true")
            })
}

/// Finds what is wrong with the marks a node writes, if anything.
///
/// A mark is `true` or `false`, and names a terminal the node has: one
/// naming a terminal that is not there marks nothing, most likely a node
/// whose type was changed and whose marks were left behind, and is refused
/// by name rather than ignored. So is one on a node whose terminals are its
/// own rules' business -- a computation's inputs, a log's sources -- and one
/// on a terminal that is optional already.
///
/// # Arguments
///
/// * `node` - The node as the configuration describes it.
///
/// # Returns
///
/// A sentence for each mark that is wrong, naming the node and the mark and
/// saying what to write instead.
pub fn mark_problems(node: &super::Node) -> Vec<String> {
    let function = function_of(node);
    let terminals = terminals_for(&node.node_type, function);
    let mut problems = Vec::new();
    for (mark, terminal) in OPTIONAL_MARKS {
        let Some(value) = node.attributes.get(mark) else {
            continue;
        };
        let name = &node.name;
        let value = value.as_str().trim();
        if value != "true" && value != "false" {
            problems.push(format!(
                "\"{name}\": {mark} is \"{value}\", and it is true or false: \
                 write true to say the node's {terminal} is meant to be left \
                 unlinked, or take the mark out"
            ));
            continue;
        }
        let Some(terminals) = terminals else {
            problems.push(format!(
                "\"{name}\": {mark} marks nothing, because a {} node's \
                 terminals are its own rules' business and not left unlinked \
                 by a mark: take it out",
                function.unwrap_or(&node.node_type)
            ));
            continue;
        };
        if !terminals.sinks.contains(&terminal)
            && !terminals.sources.contains(&terminal)
        {
            let mut has: Vec<&str> = terminals.sinks.to_vec();
            has.extend(terminals.sources);
            problems.push(format!(
                "\"{name}\": {mark} marks nothing, because a {} node has no \
                 {terminal} -- its terminals are {}: take the mark out",
                function.unwrap_or(&node.node_type),
                said(&has)
            ));
            continue;
        }
        if always_optional(&node.node_type, function, terminal) {
            problems.push(format!(
                "\"{name}\": {mark} says nothing, because a {} node's \
                 {terminal} is always optional: take the mark out",
                function.unwrap_or(&node.node_type)
            ));
        }
    }
    problems
}

/// Lists names, for a complaint.
///
/// # Arguments
///
/// * `names` - The names.
///
/// # Returns
///
/// Each quoted, joined with commas, or "none at all".
fn said(names: &[&str]) -> String {
    match names {
        [] => "none at all".to_string(),
        _ => names
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The four names, each at one end of one stream.
    ///
    /// The table itself, because everything below reads from it: a name in two
    /// streams, or two names at the same end of one, would make the pairing
    /// rule say something that is not true.
    #[test]
    fn each_terminal_is_one_end_of_one_stream() {
        assert_eq!(stream_of("world-out"), Some((false, Stream::Groundward)));
        assert_eq!(stream_of("world-in"), Some((true, Stream::Groundward)));
        assert_eq!(stream_of("moc-out"), Some((false, Stream::Vehicleward)));
        assert_eq!(stream_of("moc-in"), Some((true, Stream::Vehicleward)));
        // A computation's own input is not one of them.
        assert_eq!(stream_of("in0"), None);

        // One source and one sink per stream, which is what makes "the
        // groundward stream leaves at world-out and arrives at world-in" a
        // sentence rather than a guess.
        for stream in [Stream::Groundward, Stream::Vehicleward] {
            let ends: Vec<bool> = KNOWN
                .iter()
                .filter(|(_, _, theirs)| *theirs == stream)
                .map(|(_, sink, _)| *sink)
                .collect();
            assert_eq!(ends.len(), 2, "{}", stream.label());
            assert!(ends.contains(&true) && ends.contains(&false));
        }
    }

    /// Each terminal may be linked to exactly one other, and which.
    ///
    /// The four sentences the editor is held to: a `world-out` to a
    /// `world-in`, a `world-in` to a `world-out`, a `moc-out` to a
    /// `moc-in`, a `moc-in` to a `moc-out`. Anything else is a link
    /// that would carry one stream into the other.
    #[test]
    fn a_terminal_may_be_linked_to_one_other_terminal() {
        assert_eq!(answers("world-out"), Some("world-in"));
        assert_eq!(answers("world-in"), Some("world-out"));
        assert_eq!(answers("moc-out"), Some("moc-in"));
        assert_eq!(answers("moc-in"), Some("moc-out"));
        assert_eq!(answers("in0"), None);

        // And the pairing is from the source end to the sink end: a link
        // leaves one and arrives at the other, so the same two names the
        // other way about is a link drawn backwards.
        assert!(pairs_with("world-out", "world-in"));
        assert!(!pairs_with("world-in", "world-out"));
        assert!(pairs_with("moc-out", "moc-in"));
        assert!(!pairs_with("moc-in", "moc-out"));

        // Nothing else pairs with anything: the two streams never meet.
        let every = ["world-out", "world-in", "moc-out", "moc-in"];
        for leaves in every {
            for arrives in every {
                assert_eq!(
                    pairs_with(leaves, arrives),
                    answers(leaves) == Some(arrives)
                        && !stream_of(leaves).expect("one of the four").0,
                    "{leaves} to {arrives}"
                );
            }
        }
    }

    /// A device and the ground are the two ends of both streams.
    #[test]
    fn a_device_and_the_ground_face_each_other() {
        let device = terminals_of("i2c").expect("a device kind");
        let gateway = terminals_of("gateway_radio").expect("the ground link");

        // What the device sends arrives at the ground, and what the ground
        // sends arrives at the device: the same two streams, named from each
        // end.
        assert_eq!(device.sources, &["world-out"]);
        assert_eq!(gateway.sinks, &["world-in"]);
        assert_eq!(gateway.sources, &["moc-out"]);
        assert_eq!(device.sinks, &["moc-in"]);
    }

    /// A null node takes one stream and sends nothing on; a tee takes one
    /// stream and sends it on both.
    #[test]
    fn a_null_node_ends_one_stream_and_a_tee_sends_it_both_ways() {
        let null_gateway =
            terminals_of("null-gateway").expect("the null-gateway node");
        assert_eq!(null_gateway.sinks, &["moc-in"]);
        assert!(null_gateway.sources.is_empty());
        let null_device =
            terminals_of("null-device").expect("the null-device node");
        assert_eq!(null_device.sinks, &["world-in"]);
        assert!(null_device.sources.is_empty());

        let tee_gateway =
            terminals_of("tee-gateway").expect("the tee-gateway node");
        assert_eq!(tee_gateway.sinks, &["moc-in"]);
        let tee_device =
            terminals_of("tee-device").expect("the tee-device node");
        assert_eq!(tee_device.sinks, &["world-in"]);
        for tee in [tee_gateway, tee_device] {
            for name in ["world-out", "moc-out"] {
                assert!(tee.sources.contains(&name), "{name} is not a source");
            }
            assert!(!tee.merges);
        }
        assert_eq!(terminals_of("null"), None, "there is no null node now");
    }

    /// A ping node hears the ground and answers it: what the ground sends
    /// arrives, and the answer leaves groundward, to arrive at a gateway node.
    #[test]
    fn a_ping_node_hears_the_ground_and_answers_it() {
        let ping = terminals_of("ping").expect("the ping node");
        assert_eq!(ping.sinks, &["moc-in"]);
        assert_eq!(ping.sources, &["world-out"]);
        assert!(!ping.merges);
        assert!(pairs_with("moc-out", ping.sinks[0]));
        assert!(pairs_with(ping.sources[0], "world-in"));
    }

    /// Each app kind has the terminals its interfaces are.
    ///
    /// The five of them in one test, because the rule is one rule: a program
    /// run with an interface has the pair of terminals that interface carries,
    /// and a device that is a program has a device's.
    #[test]
    fn an_app_has_the_terminals_its_interfaces_are() {
        // The vehicle's own three. On the interface where it reads device
        // data it writes gateway data, so the first wears the ground link's
        // shape and the second a device's.
        let device_veh = terminals_of("app_device_veh").expect("a kind of app");
        assert_eq!(device_veh.sinks, &["world-in"]);
        assert_eq!(device_veh.sources, &["moc-out"]);
        assert_eq!(
            terminals_of("app_gateway_veh"),
            terminals_of("i2c"),
            "a node that is asked and answers wears a device's shape"
        );
        let all_veh = terminals_of("app_all_veh").expect("a kind of app");
        assert_eq!(all_veh.sinks, &["world-in", "moc-in"]);
        assert_eq!(all_veh.sources, &["world-out", "moc-out"]);

        // And the two that are devices. The asked one is a device, down to
        // the table it reads from; the one that is never asked is a device
        // with the sink taken away, which is the only type here with none.
        assert_eq!(terminals_of("app_all_dev"), terminals_of("i2c"));
        let pl = terminals_of("app_dev").expect("a kind of app");
        assert_eq!(pl.sources, &["world-out"]);
        assert!(pl.sinks.is_empty(), "nothing is asked of it");
        assert!(!pl.merges);
    }

    /// A node with no terminal at that end says so, and does not ask which.
    ///
    /// The complaint for an `app_dev` somebody has drawn a line to. "Which of
    /// its none" would send a reader looking for a name to write, where what
    /// they have to know is that there is nowhere for the line to go.
    #[test]
    fn a_link_to_a_node_with_no_sink_is_told_there_is_none() {
        let said = terminal_at("app_dev", None, None, true)
            .expect_err("nothing may arrive");
        assert!(said.contains("no data sink at all"), "{said}");
        assert!(!said.contains("which of them"), "{said}");

        // Named, and the name is one of the four: still refused, and said
        // the same way, the name being no help.
        let said = terminal_at("app_dev", None, Some("moc-in"), true)
            .expect_err("nothing may arrive");
        assert!(said.contains("no data sink at all"), "{said}");

        // What it does have needs no naming.
        assert_eq!(
            terminal_at("app_dev", None, None, false),
            Ok(Some("world-out".to_string()))
        );
    }

    /// The ground takes several sources into its sink, and nothing else does.
    ///
    /// Not an exception made to let the shipped examples through: the ground
    /// is the one place that can tell interleaved streams apart, because each
    /// device's telemetry arrives at its own socket and the device id is
    /// what says whose it is. A vehicle node has one link and no such label.
    #[test]
    fn only_the_ground_takes_several_sources_at_one_sink() {
        assert!(merges("gateway_radio"));
        assert!(!merges("i2c"));
        assert!(!merges("null"));
        // And a type with rules of its own is held to one, which is what a
        // mean's inputs are held to.
        assert!(!merges("compute"));
        assert!(!merges("log"));
    }

    /// A type whose terminals are its own business says so.
    #[test]
    fn a_computation_keeps_its_own_terminals() {
        assert_eq!(terminals_of("compute"), None);
        assert_eq!(terminals_of("log"), None);
        assert_eq!(terminals_of("contraption"), None);
        // And a name written on one is answered as written, for its own rules
        // to judge.
        assert_eq!(
            terminal_at("compute", None, Some("in0"), true),
            Ok(Some("in0".to_string()))
        );
        assert_eq!(terminal_at("compute", None, None, true), Ok(None));
    }

    /// A link end that names nothing takes the one terminal, where there is
    /// one.
    /// A rectangular wave has moc-out and nothing else, where every other
    /// computation's terminals are its own business: it drives a device, and
    /// a line from its world-out, or to it at all, is refused, by the
    /// function's name.
    #[test]
    fn a_rectangular_wave_sends_by_moc_out_alone() {
        let wave = Some(rectangular_wave::FUNCTION);
        let terminals = terminals_for("compute", wave).expect("fixed");
        assert_eq!(terminals.sources, ["moc-out"]);
        assert!(terminals.sinks.is_empty());
        assert_eq!(terminals_for("compute", Some("vote")), None);
        assert_eq!(terminals_for("i2c", wave), terminals_of("i2c"));

        assert_eq!(
            terminal_at("compute", wave, None, false),
            Ok(Some("moc-out".to_string()))
        );
        assert!(always_optional("compute", wave, "moc-out"));
        assert!(!always_optional("compute", wave, "world-out"));
        let said = terminal_at("compute", wave, Some("world-out"), false)
            .expect_err("no world-out");
        assert!(said.contains("rectangular_wave"), "{said}");
        let said = terminal_at("compute", wave, None, true)
            .expect_err("nothing arrives");
        assert!(said.contains("no data sink at all"), "{said}");
    }

    #[test]
    fn an_unnamed_end_is_the_only_terminal() {
        assert_eq!(
            terminal_at("i2c", None, None, false),
            Ok(Some("world-out".to_string())),
            "a device sends on its only source"
        );
        assert_eq!(
            terminal_at("gateway_radio", None, None, true),
            Ok(Some("world-in".to_string())),
            "the ground receives on its only sink"
        );

        // And a node with two of them has to be told which: a tee sends on
        // both streams, so an unnamed link from it could be either.
        let said = terminal_at("tee-gateway", None, None, false)
            .expect_err("ambiguous");
        assert!(
            said.contains("world-out") && said.contains("moc-out"),
            "{said}"
        );
    }

    /// A name the type does not have, and a name at the wrong end.
    ///
    /// Two different mistakes and two different complaints. A name the type
    /// does not have is a typo or a type confusion; a name at the wrong end is
    /// a link drawn backwards, which is worth saying in those words.
    #[test]
    fn a_terminal_is_refused_by_name_and_by_end() {
        let said = terminal_at("i2c", None, Some("to_ground"), false)
            .expect_err("no such");
        assert!(
            said.contains("to_ground") && said.contains("world-out"),
            "{said}"
        );

        let said = terminal_at("gateway_radio", None, Some("moc-out"), true)
            .expect_err("wrong end");
        assert!(
            said.contains("moc-out") && said.contains("leaves"),
            "{said}"
        );
        let said = terminal_at("tee-gateway", None, Some("moc-in"), false)
            .expect_err("wrong end");
        assert!(
            said.contains("moc-in") && said.contains("arrives"),
            "{said}"
        );
    }
}
