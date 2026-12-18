//! The F´ model of a bridge: what the `TcsBridge` component of an F´
//! deployment calls each thing tcspecial sends it, and by which ID.
//!
//! A vehicle that answers to F´ sends what each node drawn into its
//! `gateway_fprime` node produces to the bridge component, at the node's
//! `bridge_base` plus the source's node id, as a radio's sends to the ground
//! (see [`crate::graph::telemetry`]). The bridge hands each datum to the rest
//! of its deployment as a telemetry channel, and F´ knows a channel by an ID
//! and a name its dictionary gives. Here those are made from the
//! configuration, by the same counting that gives the ports, so that the
//! dictionary and the vehicle cannot disagree about which channel is which:
//!
//! * each source drawn into the node is the channel at `fprime_id_base` plus
//!   its node id, named after the source, and of the type the
//!   configuration says its data are (see [`Form`]);
//! * a consolidator drawn into it is one such channel, holding its datum,
//!   a structure of its inputs which the configuration's own XTCE
//!   describes and `tcsprotocol::consolidation::Layout::unpack` takes
//!   apart;
//! * the bridge's own channels -- what it has heard of the beacon, whether it
//!   is matched, what it has counted -- follow every node id the
//!   configuration has, so that adding a link never moves one;
//! * and the component instance's base ID is `fprime_id_base`, so an ID
//!   within the component is the node id itself.
//!
//! The model is written out as FPP and C++ for the component's build -- see
//! [`Model::fppi`] and [`Model::cpp`] -- by `tcs-verify --fprime-model`, and
//! never by hand. What it would get wrong is refused where the file is read,
//! by [`Graph::check`](super::Graph::check) through [`every`]: a source whose
//! name is not one F´ can name a channel by, or one named as a channel of the
//! bridge's own; an ID past 32 bits; and two `gateway_fprime` nodes whose IDs
//! overlap, which would be two channels under one ID in one deployment.
//!
//! This is the one place that says any of it.

use std::fmt::Write as _;

use super::telemetry::{self, Via};
use super::Graph;
use crate::gateway::GatewayKind;
use crate::graph::link_types::{self, Carries};
use crate::link_type::{Basic, LinkType};
use crate::unit::Unit;

/// One of the bridge's own channels: not a source's, and the same in every
/// model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Own {
    /// What F´ calls it.
    pub name: &'static str,
    /// Its type, as FPP writes it, from the component's own FPP.
    pub fpp_type: &'static str,
    /// What it says, for the FPP annotation the dictionary carries.
    pub about: &'static str,
}

/// The bridge's own channels, in the order their IDs are given.
///
/// The component writes each by name, so one named here and not written
/// there, or the other way about, is a build that fails rather than a
/// channel nobody fills.
pub const OWN_CHANNELS: &[Own] = &[
    Own {
        name: "BeaconStage",
        fpp_type: "Stage",
        about: "How long it has been since the vehicle's last beacon",
    },
    Own {
        name: "RestartFlag",
        fpp_type: "bool",
        about: "Whether the vehicle's last beacon had its restart flag set: \
                it has started since it was last matched",
    },
    Own {
        name: "ListeningMatched",
        fpp_type: "bool",
        about: "Whether the vehicle's beacons carry this configuration's \
                checksum, so that its data is read",
    },
    Own {
        name: "CommandingMatched",
        fpp_type: "bool",
        about: "Whether a CONNECT has been answered with this \
                configuration's checksum, so that commands go",
    },
    Own {
        name: "PacketsReceived",
        fpp_type: "U64",
        about: "Every packet received from the vehicle, data and answers",
    },
    Own {
        name: "PacketsProcessed",
        fpp_type: "U64",
        about: "Packets read and handed on",
    },
    Own {
        name: "PacketsMalformed",
        fpp_type: "U64",
        about: "Packets the configuration's definitions could not read",
    },
    Own {
        name: "PacketsMismatched",
        fpp_type: "U64",
        about: "Packets dropped because the two ends may not have been \
                flying the same configuration",
    },
    Own {
        name: "DataCutShort",
        fpp_type: "U32",
        about: "Data longer than a channel holds, whose first bytes went",
    },
    Own {
        name: "DataNotValues",
        fpp_type: "U32",
        about: "Data from a node that sends values that were not one, and \
                went to no channel",
    },
    Own {
        name: "DataNotDecisions",
        fpp_type: "U32",
        about: "Data from a node that sends decisions that were not one, \
                and went to no channel",
    },
    Own {
        name: "DataNotWholes",
        fpp_type: "U32",
        about: "Data from a node that sends whole numbers that were not one \
                of its type's width, and went to no channel",
    },
    Own {
        name: "DataNotFloats",
        fpp_type: "U32",
        about: "Data from a node that sends floats that were not one of its \
                type's width, and went to no channel",
    },
    Own {
        name: "DataNotStrings",
        fpp_type: "U32",
        about: "Data from a node that sends text that were not UTF-8 within \
                its type's most, and went to no channel",
    },
    Own {
        name: "DataNotStructures",
        fpp_type: "U32",
        about: "Data from a node that sends a structure that were not its \
                type's width, and went to no channel",
    },
    Own {
        name: "MemoryMapped",
        fpp_type: "U64",
        about: "Bytes the whole of tcspecial has mapped, as its last answer \
                to QUERY_THREADS said: what a lock of its memory is held to \
                the limit by",
    },
    Own {
        name: "MemoryResident",
        fpp_type: "U64",
        about: "Bytes of tcspecial's that are in RAM, as its last answer to \
                QUERY_THREADS said",
    },
    Own {
        name: "MemoryLocked",
        fpp_type: "U64",
        about: "Bytes of tcspecial's that are locked into RAM, as its last \
                answer to QUERY_THREADS said",
    },
    Own {
        name: "MemoryLockLimit",
        fpp_type: "U64",
        about: "The limit on what tcspecial may lock, in bytes, all ones \
                where there is none, as its last answer to QUERY_THREADS \
                said",
    },
    Own {
        name: "VehicleMemoryLocked",
        fpp_type: "bool",
        about: "Whether the vehicle's last beacon said its memory is locked \
                into RAM: false where the lock failed and it runs without",
    },
    Own {
        name: "AskStatus",
        fpp_type: "bool",
        about: "Whether the vehicle's last beacon said to ask its status: \
                something beside its nodes is wrong, which QUERY_STATUS \
                says",
    },
    Own {
        name: "SegsendStatus",
        fpp_type: "U16",
        about: "segsend's error number, as tcspecial's last answer to \
                QUERY_STATUS said: 0 where nothing is wrong with it",
    },
    Own {
        name: "SignalsStatus",
        fpp_type: "U16",
        about: "The error number of tcspecial's thread that takes SIGINT \
                and SIGTERM, as its last answer to QUERY_STATUS said: 5, \
                NoThread, where it could not be started",
    },
    Own {
        name: "NodesStatus",
        fpp_type: "U16",
        about: "The error number of tcspecial's nodes' threads, as its \
                last answer to QUERY_STATUS said: 5, NoThread, while any \
                node's could not be started and is left disabled",
    },
];

/// What a source's channel holds: what the configuration says the source's
/// data are.
///
/// It is the type the source states it sends -- see "Typed links" in the
/// design, and [`crate::graph::link_types`]. A value -- four bytes of a
/// signed count of its unit's steps, see
/// [`crate::node::vehicle::compute::from_value`] -- is a number in its unit;
/// a decision -- a `boolean`, the one byte 1 or 0, see
/// [`crate::node::vehicle::compute::from_decision`] -- is on or off; a whole
/// number -- a sensor's reading, what a set of lines is -- is a number; a
/// float is a number; a string is text; and a structure is its fields, each
/// one of those. So each has a channel of its own type, and bytes, and a
/// source whose type cannot be read, a channel of the bytes as they came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    /// The bytes, as a `Datum`: the length and the first of them.
    Datum,
    /// A value, as an `F64` in its unit, which tcsmoc-c's `tcs_value_in`
    /// reads.
    Value(Unit),
    /// A decision, as a `bool`, true for on, which tcsmoc-c's
    /// `tcs_decision_on` reads: a source that states it sends a `boolean`.
    Decision,
    /// A whole number of this type, which a source states it sends: a
    /// sensor's reading, a set of GPIO lines, a thermostat's decision sent
    /// as what a switch takes. F´'s channel for it is of that type, `U8`
    /// to `I64`, read by tcsmoc-c's `tcs_unsigned_in` or `tcs_signed_in`.
    Whole(Basic),
    /// A float of this type, `f32` or `f64`, which a source states it
    /// sends: a slider's setting, say. F´'s channel for it is `F32` or
    /// `F64`, read by tcsmoc-c's `tcs_float_in`.
    Float(Basic),
    /// Text, UTF-8, at most the bytes its `string(<most>)` states, or no
    /// most where it states none: F´'s channel for it is a string of as
    /// many bytes as a `Datum` holds, `DATUM_BYTES`, read by tcsmoc-c's
    /// `tcs_string_in`, a longer one cut at a character.
    String(Option<u32>),
    /// A structure, its fields in the order the type writes them: F´'s
    /// channel for it is a struct of its own, `Fields_<channel>`, a member
    /// for each field of that field's own form, each read as a channel of
    /// that form is.
    Structure(Vec<(String, Basic)>),
}

impl Form {
    /// Finds the form of what a node sends, as the configuration says it.
    ///
    /// # Arguments
    ///
    /// * `graph`  - The configuration.
    /// * `source` - The node's name.
    ///
    /// # Returns
    ///
    /// What the source states it sends at its `world-out`, as `link_types`
    /// reads it, as [`Form::of_basic`] makes a basic type's form, or a
    /// [`Form::Structure`] for a structure; and [`Form::Datum`] for a node
    /// that is not there or whose type cannot be read, which
    /// `Graph::check` refuses.
    pub fn of(graph: &Graph, source: &str) -> Form {
        let Some(node) = graph.node(source) else {
            return Form::Datum;
        };
        match link_types::carries(node, "world-out") {
            Ok(Carries::Only(LinkType::Basic(basic))) => Form::of_basic(basic),
            Ok(Carries::Only(LinkType::Structure(fields))) => {
                Form::Structure(fields)
            }
            _ => Form::Datum,
        }
    }

    /// Finds the form of a basic type: a source's, or a structure's field's.
    ///
    /// # Arguments
    ///
    /// * `basic` - The type.
    ///
    /// # Returns
    ///
    /// [`Form::Value`] for a value type, [`Form::Decision`] for a `boolean`,
    /// [`Form::Whole`] for a whole number, [`Form::Float`] for an `f32` or an
    /// `f64`, [`Form::String`] for a string, and [`Form::Datum`] for bytes.
    pub fn of_basic(basic: Basic) -> Form {
        match basic {
            Basic::Value(unit) => Form::Value(unit),
            Basic::Boolean => Form::Decision,
            whole if whole.is_whole() => Form::Whole(whole),
            Basic::F32 | Basic::F64 => Form::Float(basic),
            Basic::String(most) => Form::String(most),
            _ => Form::Datum,
        }
    }

    /// Gives the channel's type, as FPP writes it.
    ///
    /// # Arguments
    ///
    /// * `channel` - The channel's name, which a structure's struct is
    ///               named after.
    ///
    /// # Returns
    ///
    /// `Datum`, the component's own struct; `F32`, `F64`, `bool`, or `U8`
    /// to `I64`; `string size DATUM_BYTES`; or a structure's own struct,
    /// `Fields_<channel>`.
    pub fn fpp_type(&self, channel: &str) -> String {
        match self {
            Form::Datum => "Datum",
            Form::Whole(basic) => match basic {
                Basic::U8 => "U8",
                Basic::U16 => "U16",
                Basic::U32 => "U32",
                Basic::U64 => "U64",
                Basic::I8 => "I8",
                Basic::I16 => "I16",
                Basic::I32 => "I32",
                _ => "I64",
            },
            Form::Value(_) => "F64",
            Form::Float(Basic::F32) => "F32",
            Form::Float(_) => "F64",
            Form::Decision => "bool",
            Form::String(_) => "string size DATUM_BYTES",
            Form::Structure(_) => return struct_name(channel),
        }
        .to_string()
    }

    /// Says what the channel holds, for its annotation.
    ///
    /// # Returns
    ///
    /// The words, which follow "What \<node\> produces, node id \<n\>:" in
    /// the annotation the FPP gives the channel.
    fn about(&self) -> String {
        match self {
            Form::Datum => "its bytes".to_string(),
            Form::Value(unit) => format!("a value, in {}", unit.name()),
            Form::Decision => "a decision, true for on".to_string(),
            Form::Whole(basic) => format!("a whole number, a {}", basic.name()),
            Form::Float(basic) => format!("a float, an {}", basic.name()),
            Form::String(Some(most)) => {
                format!("text, at most {most} bytes")
            }
            Form::String(None) => "text".to_string(),
            Form::Structure(fields) => format!(
                "a structure of {}",
                fields
                    .iter()
                    .map(|(name, basic)| format!("{name}, {basic}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        }
    }

    /// Gives the channel's format, as FPP writes it after the channel, so
    /// that F´'s ground system shows a value with its unit.
    ///
    /// # Returns
    ///
    /// ` format "{} K"` for a value with a unit symbol, and nothing for a
    /// ratio, which has none, or for any other channel.
    fn fpp_format(&self) -> String {
        match self {
            Form::Value(unit) if *unit != Unit::Ratio => {
                format!(" format \"{{}} {}\"", unit.symbol())
            }
            _ => String::new(),
        }
    }
}

/// Gives the C++ that reads a datum, or a structure's field, of a form, as
/// the bridge's own readers do, each counting and saying one that is not
/// of its form.
///
/// # Arguments
///
/// * `form`  - Its form: not a [`Form::Datum`] or a [`Form::Structure`],
///             which are read whole.
/// * `datum` - The C++ expression of the datum read: `datum`, or a
///             field's own bytes.
///
/// # Returns
///
/// The declaration of what it is read into, the call that reads it, true
/// where it was one, and the expression of what was read as the channel's
/// or the member's type; `None` for a datum or a structure.
fn reader(form: &Form, datum: &str) -> Option<(String, String, String)> {
    let cast =
        |held: &str| format!("static_cast<{}>({held})", form.fpp_type(""));
    Some(match form {
        Form::Whole(basic) => {
            let width = basic.width().expect("a whole number's width");
            if matches!(basic, Basic::I8 | Basic::I16 | Basic::I32 | Basic::I64)
            {
                (
                    "I64 value = 0;".to_string(),
                    format!("this->asSigned({datum}, {width}, value)"),
                    cast("value"),
                )
            } else {
                (
                    "U64 value = 0;".to_string(),
                    format!("this->asUnsigned({datum}, {width}, value)"),
                    cast("value"),
                )
            }
        }
        Form::Float(basic) => (
            "F64 value = 0.0;".to_string(),
            format!(
                "this->asFloat({datum}, {}, value)",
                basic.width().expect("a float's width")
            ),
            cast("value"),
        ),
        Form::Value(unit) => (
            "F64 value = 0.0;".to_string(),
            format!(
                "this->asValue({datum}, {}, value)",
                cpp_string(unit.symbol())
            ),
            "value".to_string(),
        ),
        Form::Decision => (
            "bool on = false;".to_string(),
            format!("this->asDecision({datum}, on)"),
            "on".to_string(),
        ),
        // As many bytes as a Datum holds, and the nought that ends them.
        Form::String(most) => (
            "char text[DatumBytes::SIZE + 1];".to_string(),
            format!(
                "this->asString({datum}, {}, text, sizeof text)",
                most.map_or("SIZE_MAX".to_string(), |most| most.to_string())
            ),
            "Fw::String(text)".to_string(),
        ),
        Form::Datum | Form::Structure(_) => return None,
    })
}

/// Names the struct a structure's channel holds.
///
/// # Arguments
///
/// * `channel` - The channel's name.
///
/// # Returns
///
/// `Fields_<channel>`: a name of letters, digits and underscores, as the
/// channel's is, which no FPP keyword is.
fn struct_name(channel: &str) -> String {
    format!("Fields_{channel}")
}

/// One channel of a bridge's model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    /// What F´ calls it: the source's name, or one of [`OWN_CHANNELS`].
    pub name: String,
    /// Its ID within the component: the source's node id, or a number
    /// after every node id for one of the bridge's own.
    pub local: u32,
    /// Its ID in the deployment: `fprime_id_base` plus `local`.
    pub id: u32,
}

/// One source drawn into the node: its channel, and what the channel holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub channel: Channel,
    pub form: Form,
}

/// One node a command may name, and the node id the vehicle knows it by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub id: usize,
}

/// The most bytes of a datum the bridge's `Tcs.Datum` channel holds: its
/// `DATUM_BYTES`, in `fprime/Tcs/TcsBridge/TcsBridge.fpp`, which a test holds
/// this to. The bridge cuts a longer datum short and counts it; a
/// consolidation that could be longer is refused, since cut short it loses
/// members whole.
pub const BRIDGE_DATUM_BYTES: usize = 64;

/// The F´ model of the bridge at the far end of one `gateway_fprime` node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// The gateway node, which the bridge opens.
    pub gateway: String,
    /// The node's `fprime_id_base`: the component instance's base ID.
    pub id_base: u32,
    /// A channel for each source drawn into the node, in the order the
    /// links are drawn.
    pub data: Vec<Source>,
    /// The bridge's own channels, in [`OWN_CHANNELS`]' order.
    pub own: Vec<Channel>,
    /// Every node in the configuration, in node-id order, which the
    /// bridge's node commands are given by name.
    pub nodes: Vec<Named>,
}

/// What is wrong with the model a configuration would make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The node it is about.
    pub node: String,
    pub why: String,
}

/// Says whether F´ can call something by this name: an FPP identifier,
/// letters, digits and underscores, not starting with a digit.
///
/// FPP's own keywords are names like any other here, because the model
/// writes every name escaped (see `fpp_name`).
///
/// # Arguments
///
/// * `name` - The name.
///
/// # Returns
///
/// Whether it is one.
pub fn is_fprime_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Writes a name as FPP reads it, escaped so that a node called `time` or
/// `port`, which are FPP's keywords, is still a name.
///
/// # Arguments
///
/// * `name` - The name, one [`is_fprime_name`] takes.
///
/// # Returns
///
/// The name with FPP's escape before it; the dictionary carries it without.
fn fpp_name(name: &str) -> String {
    format!("${name}")
}

/// Makes the model of the bridge at the far end of one `gateway_fprime`
/// node.
///
/// # Arguments
///
/// * `graph`   - The configuration.
/// * `gateway` - The `gateway_fprime` node's name.
///
/// # Returns
///
/// The model.
///
/// # Errors
///
/// [`Refused`] when there is no such `gateway_fprime` node, when it states no
/// `fprime_id_base` that reads as a whole number, when its links to the
/// bridge cannot be counted (see [`telemetry::of`]), when a source drawn into
/// it is not named as F´ can name a channel, or is named as one of the
/// bridge's own, or when an ID would pass 32 bits.
pub fn of(graph: &Graph, gateway: &str) -> Result<Model, Refused> {
    let refused = |why: String| Refused {
        node: gateway.to_string(),
        why,
    };
    let node = graph
        .node(gateway)
        .filter(|n| {
            GatewayKind::of_node_type(&n.node_type) == Some(GatewayKind::Fprime)
        })
        .ok_or_else(|| {
            refused(format!(
                "there is no gateway_fprime node called \"{gateway}\": name \
                 the one the bridge is to be"
            ))
        })?;
    let base = node
        .attributes
        .get("fprime_id_base")
        .ok_or_else(|| {
            refused(format!(
                "\"{gateway}\" states no fprime_id_base, which is where the \
                 bridge's F´ IDs begin"
            ))
        })
        .and_then(|said| {
            crate::whole::whole_u32(said.as_str()).map_err(|why| {
                refused(format!("\"{gateway}\": fprime_id_base: {why}"))
            })
        })?;
    let links = telemetry::of(graph).map_err(|r| Refused {
        node: r.node.unwrap_or_else(|| gateway.to_string()),
        why: r.why,
    })?;

    // Every ID within the component, then each counted on from the base:
    // nought past 32 bits is an ID that wraps onto another.
    let at = |name: &str, local: usize| -> Result<Channel, Refused> {
        u32::try_from(local)
            .ok()
            .and_then(|local| {
                base.checked_add(local).map(|id| Channel {
                    name: name.to_string(),
                    local,
                    id,
                })
            })
            .ok_or_else(|| {
                refused(format!(
                    "\"{gateway}\": fprime_id_base is {base:#x}, and \
                     \"{name}\", at {local} past it, would be past the last \
                     F´ ID, {:#x}: lower fprime_id_base",
                    u32::MAX
                ))
            })
    };

    // The sources whose readings reach the bridge, each once: those drawn
    // into the node.
    let mut sources: Vec<(String, usize)> = Vec::new();
    for link in links
        .iter()
        .filter(|l| l.via == Via::Gateway(gateway.to_string()))
    {
        if !sources.iter().any(|(name, _)| *name == link.source) {
            sources.push((link.source.clone(), link.id));
        }
    }

    let mut data = Vec::new();
    for (source, id) in &sources {
        let reaches = format!("is drawn into \"{gateway}\"");
        if !is_fprime_name(source) {
            return Err(Refused {
                node: source.clone(),
                why: format!(
                    "\"{source}\" {reaches}, and the F´ bridge names a \
                     channel after it, which F´ cannot do with that name: \
                     rename the node with letters, digits and underscores, \
                     starting with a letter"
                ),
            });
        }
        if let Some(Ok((_, layout))) = graph
            .node(source)
            .and_then(|node| crate::consolidation::Layout::of_node(graph, node))
        {
            if layout.largest_bytes() > BRIDGE_DATUM_BYTES {
                return Err(Refused {
                    node: source.clone(),
                    why: format!(
                        "\"{source}\" {reaches}, and its consolidation may be \
                         {} bytes, more than the {BRIDGE_DATUM_BYTES} the F´ \
                         bridge's channel holds: give it fewer inputs, or \
                         strings and bytes with smaller mosts, or split it \
                         in two",
                        layout.largest_bytes()
                    ),
                });
            }
        }
        if let Some(own) = OWN_CHANNELS.iter().find(|o| o.name == *source) {
            return Err(Refused {
                node: source.clone(),
                why: format!(
                    "\"{source}\" {reaches}, and the F´ bridge names a \
                     channel after it, but {} is the bridge's own channel \
                     saying {}: rename the node",
                    own.name,
                    own.about.to_lowercase()
                ),
            });
        }
        data.push(Source {
            channel: at(source, *id)?,
            form: Form::of(graph, source),
        });
    }
    let own = OWN_CHANNELS
        .iter()
        .enumerate()
        .map(|(k, o)| at(o.name, graph.nodes.len() + k))
        .collect::<Result<Vec<_>, _>>()?;
    let nodes = telemetry::ids(graph)
        .into_iter()
        .map(|(name, id)| Named { name, id })
        .collect::<Vec<_>>();
    let mut nodes = nodes;
    nodes.sort_by_key(|n| n.id);

    Ok(Model {
        gateway: gateway.to_string(),
        id_base: base,
        data,
        own,
        nodes,
    })
}

/// Makes the model of every bridge the configuration has, and refuses two
/// whose IDs overlap.
///
/// A `gateway_fprime` node whose `fprime_id_base` is missing or does not
/// read, or whose links to the ground cannot be counted, is left out:
/// [`crate::graph::reach::reach_of`] and the ground links' own check say what
/// is wrong with those, and say it once.
///
/// # Arguments
///
/// * `graph` - The configuration.
///
/// # Returns
///
/// A model per `gateway_fprime` node, in the order the nodes are written.
///
/// # Errors
///
/// [`Refused`] for what [`of`] refuses, and for two nodes whose IDs -- from
/// `fprime_id_base` to the last of the bridge's own channels -- overlap.
pub fn every(graph: &Graph) -> Result<Vec<Model>, Refused> {
    if telemetry::of(graph).is_err() {
        return Ok(Vec::new());
    }
    let mut models: Vec<Model> = Vec::new();
    for node in graph.nodes.iter().filter(|n| {
        GatewayKind::of_node_type(&n.node_type) == Some(GatewayKind::Fprime)
    }) {
        let reads = node
            .attributes
            .get("fprime_id_base")
            .is_some_and(|b| crate::whole::whole_u32(b.as_str()).is_ok());
        if !reads {
            continue;
        }
        let model = of(graph, &node.name)?;
        if let Some(first) = models.iter().find(|m| {
            m.id_base <= model.last_id() && model.id_base <= m.last_id()
        }) {
            return Err(Refused {
                node: model.gateway.clone(),
                why: format!(
                    "\"{}\" gives its F´ bridge the IDs {:#x} to {:#x}, and \
                     \"{}\" gives its own {:#x} to {:#x}: two channels of one \
                     deployment would share an ID. Move one fprime_id_base \
                     past the other's last",
                    first.gateway,
                    first.id_base,
                    first.last_id(),
                    model.gateway,
                    model.id_base,
                    model.last_id()
                ),
            });
        }
        models.push(model);
    }
    Ok(models)
}

impl Model {
    /// Gives the last ID the model uses, which is its last own channel's.
    ///
    /// # Returns
    ///
    /// The ID.
    pub fn last_id(&self) -> u32 {
        self.own.last().map_or(self.id_base, |c| c.id)
    }

    /// Gives how many bytes the longest node name has, which a node command
    /// carries as its argument.
    ///
    /// # Returns
    ///
    /// The length, at least one: FPP has no string of size nought.
    pub fn node_name_bytes(&self) -> usize {
        self.nodes
            .iter()
            .map(|n| n.name.len())
            .max()
            .unwrap_or(0)
            .max(1)
    }

    /// Writes the model as FPP, which the `TcsBridge` component includes
    /// inside its definition: its constants and every telemetry channel.
    ///
    /// # Arguments
    ///
    /// * `from`   - The configuration it was made from, as named, for the
    ///              comment at the top.
    /// * `digest` - That configuration's digest, which the bridge holds the
    ///              configuration it opens to.
    ///
    /// # Returns
    ///
    /// The FPP.
    pub fn fppi(&self, from: &str, digest: &str) -> String {
        let mut out = String::new();
        let line = |out: &mut String, text: String| {
            out.push_str(&text);
            out.push('\n');
        };
        line(&mut out, generated_by("#", from, digest));
        line(
            &mut out,
            "\n# The configuration this model was made from, which the bridge \
             refuses to run\n# without."
                .to_string(),
        );
        line(
            &mut out,
            format!("constant CONFIGURATION_DIGEST = \"{digest}\""),
        );
        line(&mut out, "\n# The gateway node the bridge is.".to_string());
        line(
            &mut out,
            format!("constant GATEWAY_NODE = {}", fpp_string(&self.gateway)),
        );
        line(
            &mut out,
            "\n# Its fprime_id_base, which the deployment gives the component \
             instance as\n# its base ID."
                .to_string(),
        );
        line(&mut out, format!("constant ID_BASE = {:#x}", self.id_base));
        line(
            &mut out,
            "\n# How long a node's name may be, which a node command carries."
                .to_string(),
        );
        line(
            &mut out,
            format!("constant NODE_NAME_BYTES = {}", self.node_name_bytes()),
        );
        line(
            &mut out,
            format!(
                "\n# What each node drawn into {} produces: the channel at \
                 its node id.",
                self.gateway
            ),
        );
        for Source { channel, form } in &self.data {
            // A structure's struct first, a member for each field, of the
            // type a channel of that field's form would be.
            if let Form::Structure(fields) = form {
                line(
                    &mut out,
                    format!(
                        "@ The fields of what {} produces\nstruct {} {{",
                        channel.name,
                        struct_name(&channel.name)
                    ),
                );
                for (name, basic) in fields {
                    line(
                        &mut out,
                        format!(
                            "  {}: {}",
                            fpp_name(name),
                            Form::of_basic(*basic).fpp_type(name)
                        ),
                    );
                }
                line(&mut out, "}".to_string());
            }
            line(
                &mut out,
                format!(
                    "@ What {} produces, node id {}: {}\ntelemetry {}: {} \
                     id {}{}",
                    channel.name,
                    channel.local,
                    form.about(),
                    fpp_name(&channel.name),
                    form.fpp_type(&channel.name),
                    channel.local,
                    form.fpp_format()
                ),
            );
        }
        line(
            &mut out,
            "\n# The bridge's own, after every node id.".to_string(),
        );
        for (channel, own) in self.own.iter().zip(OWN_CHANNELS) {
            line(
                &mut out,
                format!(
                    "@ {}\ntelemetry {}: {} id {}",
                    own.about,
                    fpp_name(own.name),
                    own.fpp_type,
                    channel.local
                ),
            );
        }
        out
    }

    /// Writes the model as C++: the two member functions of `TcsBridge`
    /// that differ from one configuration to another, which say which
    /// channel a source's datum is written to, as what, and which node id
    /// a node's name is. A datum is made into a channel's type by the
    /// component's own `asDatum`, `asValue` and `asDecision`, which are the
    /// same in every model; the model says only which.
    ///
    /// # Arguments
    ///
    /// * `from`   - The configuration it was made from, as named, for the
    ///              comment at the top.
    /// * `digest` - That configuration's digest.
    ///
    /// # Returns
    ///
    /// The C++, which compiles with the component's own header.
    pub fn cpp(&self, from: &str, digest: &str) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "{}", generated_by("//", from, digest));
        out.push_str(
            "\n#include <cstdint>\n#include <cstring>\n\n\
             #include \"Tcs/TcsBridge/TcsBridge.hpp\"\n\nnamespace Tcs {\n\n",
        );
        out.push_str("bool TcsBridge::writeDatum(const tcs_datum &datum)\n{\n");
        for Source { channel, form } in &self.data {
            let _ = writeln!(
                out,
                "\tif (std::strcmp(datum.source, {}) == 0) {{",
                cpp_string(&channel.name)
            );
            match form {
                Form::Datum => {
                    let _ = writeln!(
                        out,
                        "\t\tthis->tlmWrite_{}(this->asDatum(datum));",
                        channel.name
                    );
                }
                // Its width checked, then each field read from its own
                // bytes as a channel of its form is, and the struct written
                // only where every field read.
                Form::Structure(fields) => {
                    let width: usize = fields
                        .iter()
                        .map(|(_, basic)| basic.width().unwrap_or(0))
                        .sum();
                    // FPP names a type the component defines after the
                    // component as well, in C++.
                    let _ = writeln!(
                        out,
                        "\t\tif (this->asStructure(datum, {width})) {{\n\t\t\t\
                         TcsBridge_{} fields;\n\t\t\tbool read = true;",
                        struct_name(&channel.name)
                    );
                    let mut at = 0;
                    for (name, basic) in fields {
                        let wide = basic.width().unwrap_or(0);
                        let field =
                            format!("this->fieldOf(datum, {at}, {wide})");
                        if let Some((held, reads, value)) =
                            reader(&Form::of_basic(*basic), &field)
                        {
                            let _ = writeln!(
                                out,
                                "\t\t\t{{\n\t\t\t\t{held}\n\t\t\t\t\
                                 read = {reads} && read;\n\t\t\t\t\
                                 fields.set_{name}({value});\n\t\t\t}}"
                            );
                        }
                        at += wide;
                    }
                    let _ = writeln!(
                        out,
                        "\t\t\tif (read) {{\n\t\t\t\t\
                         this->tlmWrite_{}(fields);\n\t\t\t}}\n\t\t}}",
                        channel.name
                    );
                }
                form => {
                    if let Some((held, reads, value)) = reader(form, "datum") {
                        let _ = writeln!(
                            out,
                            "\t\t{held}\n\t\tif ({reads}) {{\n\t\t\t\
                             this->tlmWrite_{}({value});\n\t\t}}",
                            channel.name
                        );
                    }
                }
            }
            out.push_str("\t\treturn true;\n\t}\n");
        }
        out.push_str("\treturn false;\n}\n\n");
        out.push_str(
            "bool TcsBridge::nodeId(const char *name, U32 &id)\n{\n\t\
             static const struct {\n\t\tconst char *name;\n\t\tU32 id;\n\t} \
             NODES[] = {\n",
        );
        for node in &self.nodes {
            let _ = writeln!(
                out,
                "\t\t{{ {}, {} }},",
                cpp_string(&node.name),
                node.id
            );
        }
        out.push_str(
            "\t};\n\tfor (const auto &node : NODES) {\n\t\t\
             if (std::strcmp(name, node.name) == 0) {\n\t\t\t\
             id = node.id;\n\t\t\treturn true;\n\t\t}\n\t}\n\t\
             return false;\n}\n\n} // namespace Tcs\n",
        );
        out
    }
}

/// Says, as a comment, that a file was written from a configuration and is
/// not to be edited.
///
/// # Arguments
///
/// * `comment` - What starts a comment in the file's language.
/// * `from`    - The configuration, as named.
/// * `digest`  - Its digest.
///
/// # Returns
///
/// The comment, three lines.
fn generated_by(comment: &str, from: &str, digest: &str) -> String {
    format!(
        "{comment} The F´ model of a TcsBridge, written by tcs-verify \
         --fprime-model from\n{comment} {from}, sha256 {digest}.\n{comment} Not \
         to be edited: change the configuration and write it again."
    )
}

/// Writes text as an FPP string, its quotes and backslashes escaped.
///
/// # Arguments
///
/// * `text` - The text.
///
/// # Returns
///
/// The string, quoted.
fn fpp_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Writes text as a C++ string literal. Every byte that is not printable
/// ASCII, or that a literal would read as something else, is an octal
/// escape of three digits, which -- unlike a hex escape -- never takes in
/// the character after it.
///
/// # Arguments
///
/// * `text` - The text.
///
/// # Returns
///
/// The literal, quoted.
fn cpp_string(text: &str) -> String {
    let mut out = String::from("\"");
    for byte in text.bytes() {
        if (byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\' | b'?'))
            || byte == b' '
        {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "\\{byte:03o}");
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The fprime example, as shipped.
    fn example() -> Graph {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        Graph::load(root.join("examples/fprime/fprime.ytcs"))
            .expect("the example reads")
    }

    /// The example with its `gateway_fprime` node's `fprime_id_base` set.
    ///
    /// # Arguments
    ///
    /// * `base` - What to set it to.
    ///
    /// # Returns
    ///
    /// The configuration.
    fn based_at(base: &str) -> Graph {
        let mut graph = example();
        graph
            .nodes
            .iter_mut()
            .find(|n| n.name == "fsw")
            .expect("fsw")
            .attributes
            .insert("fprime_id_base".to_string(), crate::Scalar::of(base));
        graph
    }

    /// A consolidator drawn into the node is a channel of its own, holding
    /// its datum; its inputs, not drawn in themselves, have none. The
    /// label, a string(8), is a string channel.
    #[test]
    fn a_consolidator_is_one_channel() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = tcsos::fs::read_to_string(
            root.join("tests/consolidator/yamcs.ytcs"),
        )
        .expect("it reads")
        .replace("gateway: \"yamcs\"", "gateway: \"fprime\"")
        .replace("type gateway_yamcs", "type gateway_fprime")
        .replace(
            "ground_base: \"127.0.0.1:26700\"",
            "bridge_base: \"127.0.0.1:26700\"\n        \
                     fprime_id_base: \"0x3000\"",
        )
        .lines()
        .filter(|line| !line.contains("apid"))
        .map(|line| format!("{line}\n"))
        .collect::<String>();
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("fprime.ytcs");
        tcsos::fs::write(&path, text).expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let model = of(&graph, "gateway").expect("a model");
        assert_eq!(
            model
                .data
                .iter()
                .map(|s| (
                    s.channel.name.as_str(),
                    s.channel.id,
                    s.form.clone()
                ))
                .collect::<Vec<_>>(),
            vec![
                ("label", 0x3001, Form::String(Some(8))),
                ("pack", 0x3002, Form::Datum),
            ]
        );
    }

    /// A consolidation that may be longer than the bridge's channel holds
    /// is refused, naming the consolidator: the label's string(8) become a
    /// string(61) makes it 65 bytes at most, a u16, a boolean, and the
    /// string with its count. And the bridge's channel is as long as its
    /// FPP says.
    #[test]
    fn a_consolidation_too_long_for_the_bridge_is_refused() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = tcsos::fs::read_to_string(
            root.join("tests/consolidator/yamcs.ytcs"),
        )
        .expect("it reads")
        .replace("gateway: \"yamcs\"", "gateway: \"fprime\"")
        .replace("type gateway_yamcs", "type gateway_fprime")
        .replace(
            "ground_base: \"127.0.0.1:26700\"",
            "bridge_base: \"127.0.0.1:26700\"\n        \
                     fprime_id_base: \"0x3000\"",
        )
        .replace("string(8)", "string(61)")
        .lines()
        .filter(|line| !line.contains("apid"))
        .map(|line| format!("{line}\n"))
        .collect::<String>();
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("fprime.ytcs");
        tcsos::fs::write(&path, text).expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let refused = of(&graph, "gateway").expect_err("too long");
        assert_eq!(refused.node, "pack");
        assert!(refused.why.contains("64"), "{}", refused.why);

        let fpp = tcsos::fs::read_to_string(
            root.join("fprime/Tcs/TcsBridge/TcsBridge.fpp"),
        )
        .expect("the bridge's FPP reads");
        assert!(
            fpp.contains(&format!(
                "constant DATUM_BYTES = {BRIDGE_DATUM_BYTES}\n"
            )),
            "TcsBridge.fpp's DATUM_BYTES is not {BRIDGE_DATUM_BYTES}"
        );
    }

    /// heater_wanted, node id 2, a thermostat, is the channel 0x3002,
    /// named after it and holding a decision; the thermometer, node id 3,
    /// is 0x3003 and holds the i16 it reads; zone_temp, node id 4, a
    /// conversion,
    /// is 0x3004 and holds a temperature; and the bridge's own follow the
    /// last node id.
    #[test]
    fn a_source_is_its_device_id_past_the_base() {
        let model = of(&example(), "fsw").expect("a model");
        assert_eq!(model.id_base, 0x3000);
        // In node-id order, which is not always the order of the links.
        let mut data = model.data.clone();
        data.sort_by_key(|s| s.channel.local);
        assert_eq!(
            data,
            vec![
                Source {
                    channel: Channel {
                        name: "heater_wanted".to_string(),
                        local: 2,
                        id: 0x3002,
                    },
                    form: Form::Decision,
                },
                Source {
                    channel: Channel {
                        name: "thermometer".to_string(),
                        local: 3,
                        id: 0x3003,
                    },
                    form: Form::Whole(Basic::I16),
                },
                Source {
                    channel: Channel {
                        name: "zone_temp".to_string(),
                        local: 4,
                        id: 0x3004,
                    },
                    form: Form::Value(Unit::Kelvin),
                },
            ]
        );
        assert_eq!(model.own.len(), OWN_CHANNELS.len());
        assert_eq!(model.own[0].local, 5);
        assert_eq!(model.own[0].id, 0x3005);
        assert_eq!(model.last_id(), 0x3004 + OWN_CHANNELS.len() as u32);
        let names: Vec<_> =
            model.nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(
            names,
            ["fsw", "heater", "heater_wanted", "thermometer", "zone_temp"]
        );
        assert_eq!(model.node_name_bytes(), "heater_wanted".len());
    }

    /// The node id is the one the vehicle counts ports by: the channel
    /// and the port agree for every source.
    #[test]
    fn a_channel_and_its_port_count_alike() {
        let graph = example();
        let model = of(&graph, "fsw").expect("a model");
        for link in telemetry::of(&graph).expect("links") {
            let channel = &model
                .data
                .iter()
                .find(|s| s.channel.name == link.source)
                .expect("a channel for every link")
                .channel;
            assert_eq!(channel.local as usize, link.id);
        }
    }

    /// The FPP names every channel escaped, with its ID, and states the
    /// constants the component and the deployment are built with.
    #[test]
    fn the_fpp_says_every_channel_and_constant() {
        let fpp = of(&example(), "fsw")
            .expect("a model")
            .fppi("examples/fprime/fprime.ytcs", "0123");
        for said in [
            "constant CONFIGURATION_DIGEST = \"0123\"",
            "constant GATEWAY_NODE = \"fsw\"",
            "constant ID_BASE = 0x3000",
            "constant NODE_NAME_BYTES = 13",
            "telemetry $heater_wanted: bool id 2",
            "telemetry $thermometer: I16 id 3",
            "telemetry $zone_temp: F64 id 4 format \"{} K\"",
            "telemetry $BeaconStage: Stage id 5",
            "telemetry $DataCutShort: U32 id 13",
            "telemetry $DataNotValues: U32 id 14",
            "telemetry $DataNotDecisions: U32 id 15",
            "telemetry $DataNotWholes: U32 id 16",
            "telemetry $DataNotFloats: U32 id 17",
            "telemetry $DataNotStrings: U32 id 18",
            "telemetry $DataNotStructures: U32 id 19",
        ] {
            assert!(fpp.contains(said), "{said} in:\n{fpp}");
        }
    }

    /// A source that states it sends an f32 or an f64 has an F32 or an F64
    /// channel, which the C++ writes through the component's asFloat at
    /// the float's width, not its bytes as a Datum.
    #[test]
    fn a_float_has_a_float_channel() {
        let mut model = of(&example(), "fsw").expect("a model");
        for (name, basic) in [("knob", Basic::F32), ("dial", Basic::F64)] {
            model.data.push(Source {
                channel: Channel {
                    name: name.to_string(),
                    local: 0,
                    id: 0,
                },
                form: Form::Float(basic),
            });
        }
        let cpp = model.cpp("x", "0123");
        for (name, width, fpp) in [("knob", 4, "F32"), ("dial", 8, "F64")] {
            let said = format!(
                "if (this->asFloat(datum, {width}, value)) {{\n\t\t\t\
                 this->tlmWrite_{name}(static_cast<{fpp}>(value));"
            );
            assert!(cpp.contains(&said), "{said} in:\n{cpp}");
        }
        assert_eq!(Form::Float(Basic::F32).about(), "a float, an f32");
    }

    /// A source that states a string has a string channel as large as a
    /// Datum, read through the component's asString held to the string's
    /// most; one that states a structure has a struct of its own, a member
    /// for each field of that field's form, read from the field's own
    /// bytes once the whole is its width, and written only where every
    /// field read.
    #[test]
    fn a_string_and_a_structure_have_channels_of_their_own() {
        let mut model = of(&example(), "fsw").expect("a model");
        let fields = LinkType::of("x: i16, on: boolean, t: kelvin, g: f32")
            .expect("a structure");
        let LinkType::Structure(fields) = fields else {
            panic!("a structure");
        };
        for (name, form) in [
            ("label", Form::String(Some(16))),
            ("note", Form::String(None)),
            ("pose", Form::Structure(fields)),
        ] {
            model.data.push(Source {
                channel: Channel {
                    name: name.to_string(),
                    local: 0,
                    id: 0,
                },
                form,
            });
        }
        let fpp = model.fppi("x", "0123");
        for said in [
            "telemetry $label: string size DATUM_BYTES id 0",
            "struct Fields_pose {\n  $x: I16\n  $on: bool\n  $t: F64\n  \
             $g: F32\n}\n",
            "telemetry $pose: Fields_pose id 0",
        ] {
            assert!(fpp.contains(said), "{said} in:\n{fpp}");
        }
        let cpp = model.cpp("x", "0123");
        for said in [
            "if (this->asString(datum, 16, text, sizeof text)) {\n\t\t\t\
             this->tlmWrite_label(Fw::String(text));",
            "if (this->asString(datum, SIZE_MAX, text, sizeof text)) {",
            "if (this->asStructure(datum, 11)) {\n\t\t\t\
             TcsBridge_Fields_pose fields;",
            "read = this->asSigned(this->fieldOf(datum, 0, 2), 2, value) \
             && read;\n\t\t\t\tfields.set_x(static_cast<I16>(value));",
            "read = this->asDecision(this->fieldOf(datum, 2, 1), on) && read;",
            "read = this->asValue(this->fieldOf(datum, 3, 4), \"K\", value) \
             && read;",
            "read = this->asFloat(this->fieldOf(datum, 7, 4), 4, value) && \
             read;\n\t\t\t\tfields.set_g(static_cast<F32>(value));",
            "if (read) {\n\t\t\t\tthis->tlmWrite_pose(fields);",
        ] {
            assert!(cpp.contains(said), "{said} in:\n{cpp}");
        }
    }

    /// The C++ writes each source's channel by its name, as its form says,
    /// and knows every node's id.
    #[test]
    fn the_cpp_says_every_source_and_node() {
        let cpp = of(&example(), "fsw").expect("a model").cpp("x", "0123");
        assert!(
            cpp.contains(
                "if (this->asSigned(datum, 2, value)) {\n\t\t\t\
                 this->tlmWrite_thermometer(static_cast<I16>(value));"
            ),
            "{cpp}"
        );
        assert!(
            cpp.contains(
                "if (this->asValue(datum, \"K\", value)) {\n\t\t\t\
                 this->tlmWrite_zone_temp(value);"
            ),
            "{cpp}"
        );
        assert!(
            cpp.contains(
                "if (this->asDecision(datum, on)) {\n\t\t\t\
                 this->tlmWrite_heater_wanted(on);"
            ),
            "{cpp}"
        );
        assert!(cpp.contains("{ \"heater\", 1 },"), "{cpp}");
        assert!(cpp.contains("{ \"thermometer\", 3 },"), "{cpp}");
    }

    /// A name that is no F´ name is refused, naming the node; a keyword of
    /// FPP's is not, because the model escapes it.
    #[test]
    fn a_source_f_prime_cannot_name_is_refused() {
        assert!(is_fprime_name("thermometer"));
        assert!(is_fprime_name("_t2"));
        assert!(is_fprime_name("time"));
        for bad in ["", "2t", "zone-temp", "zone temp", "é"] {
            assert!(!is_fprime_name(bad), "{bad:?}");
        }

        let mut graph = example();
        let rename = |graph: &mut Graph, to: &str| {
            graph
                .nodes
                .iter_mut()
                .find(|n| n.name == "thermometer")
                .expect("thermometer")
                .name = to.to_string();
            for link in &mut graph.links {
                if link.from.starts_with("thermometer") {
                    link.from = link.from.replacen("thermometer", to, 1);
                }
            }
        };
        rename(&mut graph, "zone-temp");
        let refused = of(&graph, "fsw").expect_err("not an F´ name");
        assert_eq!(refused.node, "zone-temp");
        assert!(refused.why.contains("letters, digits"), "{}", refused.why);

        let mut graph = example();
        rename(&mut graph, "BeaconStage");
        let refused = of(&graph, "fsw").expect_err("the bridge's own name");
        assert!(refused.why.contains("bridge's own"), "{}", refused.why);
    }

    /// A base so high that the bridge's own channels would pass 32 bits is
    /// refused, saying to lower it.
    #[test]
    fn an_id_past_32_bits_is_refused() {
        let refused =
            of(&based_at("0xfffffff8"), "fsw").expect_err("past 32 bits");
        assert!(
            refused.why.contains("lower fprime_id_base"),
            "{}",
            refused.why
        );
        assert!(of(&based_at("0xffffffe3"), "fsw").is_ok());
        assert!(of(&based_at("0xffffffe4"), "fsw").is_err());
    }

    /// Two bridges whose IDs overlap are refused, naming both and their
    /// ranges; apart, they are two models.
    #[test]
    fn two_bridges_whose_ids_overlap_are_refused() {
        let add_second = |base: &str| {
            let mut graph = example();
            let mut second = graph
                .nodes
                .iter()
                .find(|n| n.name == "fsw")
                .expect("fsw")
                .clone();
            second.name = "fsw2".to_string();
            second
                .attributes
                .insert("fprime_id_base".to_string(), crate::Scalar::of(base));
            second.attributes.insert(
                "address".to_string(),
                crate::Scalar::of("127.0.0.1:9601"),
            );
            second.attributes.insert(
                "bridge_base".to_string(),
                crate::Scalar::of("127.0.0.1:9800"),
            );
            graph.nodes.push(second);
            graph
        };
        let refused = every(&add_second("0x3005")).expect_err("overlap");
        assert_eq!(refused.node, "fsw2");
        assert!(refused.why.contains("\"fsw\""), "{}", refused.why);
        assert!(refused.why.contains("0x3005"), "{}", refused.why);

        let models = every(&add_second("0x4000")).expect("apart");
        assert_eq!(models.len(), 2);
    }

    /// A value is a temperature by the type the node that sends it states --
    /// a conversion, a vote -- a decision is on or off where a node states it
    /// sends a boolean, and a whole number is one where it states that: a
    /// sensor's reading, a thermostat's decision sent as the u8 a switch
    /// takes, what a switch's lines were told. A node the configuration
    /// lacks is bytes.
    #[test]
    fn only_a_node_that_sends_values_has_a_temperature() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let thermostat =
            Graph::load(root.join("examples/thermostat/thermostat.ytcs"))
                .expect("the example reads");
        assert_eq!(Form::of(&thermostat, "to_k1"), Form::Value(Unit::Kelvin));
        assert_eq!(
            Form::of(&thermostat, "consensus_temp"),
            Form::Value(Unit::Kelvin)
        );
        assert_eq!(Form::of(&thermostat, "thermostat"), Form::Whole(Basic::U8));
        assert_eq!(Form::of(&thermostat, "temp_1"), Form::Whole(Basic::I16));
        // Driven lines that report what they were told: the number.
        assert_eq!(
            Form::of(&thermostat, "gpio-out-tmass1"),
            Form::Whole(Basic::U8)
        );
        assert_eq!(Form::Whole(Basic::U8).fpp_type("x"), "U8");
        assert_eq!(Form::of(&thermostat, "nobody"), Form::Datum);
        assert_eq!(Form::Value(Unit::Volt).fpp_type("x"), "F64");
        assert_eq!(Form::Datum.fpp_type("x"), "Datum");
        assert_eq!(Form::Float(Basic::F32).fpp_type("x"), "F32");
        assert_eq!(Form::Float(Basic::F64).fpp_type("x"), "F64");
        assert_eq!(Form::Decision.fpp_type("x"), "bool");
    }

    /// A C++ literal escapes what would end it or be read as something else.
    #[test]
    fn a_cpp_literal_escapes_what_it_must() {
        assert_eq!(cpp_string("heater"), "\"heater\"");
        assert_eq!(cpp_string("a\"b\\c?d"), "\"a\\042b\\134c\\077d\"");
        assert_eq!(cpp_string("é"), "\"\\303\\251\"");
        assert_eq!(fpp_string("a\"b"), "\"a\\\"b\"");
    }
}
