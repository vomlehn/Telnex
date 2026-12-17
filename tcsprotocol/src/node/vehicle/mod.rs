//! What the vehicle itself runs: the attributes, and how they are checked.
//!
//! A computation and a log are node types like any other -- each is named in a
//! configuration, each takes what arrives and does something with it -- and
//! what tells them from a device is that nothing is bolted to the vehicle for
//! them. They are parts of the telemetry and control system itself, and they
//! are what the configuration's `vehicle` section holds.
//!
//! The arithmetic and the writing are `tcspecial::node::vehicle`; what is here
//! is what a file may say and what is wrong with what it says.
//!
//! Three of this family's types are not here but in `super::app`: the app
//! nodes, which are programs of the vehicle's own taking part in the graph
//! over the file interfaces `tcsapp` describes. Two of that module's five
//! kinds are devices, so the rule about any of them sits beside both
//! families rather than inside one.

// Consistent Overhead Byte Stuffing, for a device whose frames end in a zero.
pub mod cobs;
// Computation aboard: what a compute node may say, the arithmetic being
// tcspecial's.
pub mod compute;
// Frames that start with their length, perhaps with a CRC after them.
pub mod length_framed;
// Somewhere data stops rather than being passed on.
pub mod log;
// What a ping from the ground says, and the answer the vehicle sends back.
pub mod ping;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Scalar;

/// Whether a node type is a framing node's: one that takes frames from a
/// device and sends on what they framed, and frames what goes to it.
///
/// # Arguments
///
/// * `node_type` - The type, as a configuration spells it.
///
/// # Returns
///
/// True for `cobs` and `length-framed`.
pub fn is_framing(node_type: &str) -> bool {
    node_type == cobs::NODE_TYPE || node_type == length_framed::NODE_TYPE
}

/// Refuses every attribute of a node that is not one of its type's.
///
/// An attribute nothing reads is most likely a misspelling, and a node
/// whose misspelled attribute was ignored would run with the default and
/// look exactly like one configured: so it is refused, by name, with the
/// right spelling where it is a hyphen or an underscore away.
///
/// # Arguments
///
/// * `what`       - The node's name, for the message.
/// * `node_type`  - Its type, for the message.
/// * `own`        - The attributes its type takes.
/// * `attributes` - The node's attributes as the file states them.
///
/// # Returns
///
/// `Ok(())` where every attribute is one of `own`.
///
/// # Errors
///
/// A message naming the first attribute that is not.
pub fn only_these(
    what: &str,
    node_type: &str,
    own: &[&str],
    attributes: &BTreeMap<String, Scalar>,
) -> Result<(), String> {
    // A mark that a terminal may be left unlinked is every type's, and
    // judged where the terminals are: see `crate::graph::terminals`.
    let Some(stray) = attributes.keys().find(|a| {
        !own.contains(&a.as_str())
            && !crate::graph::terminals::is_optional_mark(a)
    }) else {
        return Ok(());
    };
    Err(
        match crate::graph::spelled(stray, |other| own.contains(&other)) {
            Some(hint) => format!(
                "\"{what}\": there is nothing called \"{stray}\" on a \
                 {node_type} node: {hint}"
            ),
            None => format!(
                "\"{what}\": there is nothing called \"{stray}\" on a \
                 {node_type} node. It takes {}",
                own.join(", ")
            ),
        },
    )
}

/// Whether a program a node runs is started again when it stops.
///
/// Two of this family's node types run one -- a computation whose function is
/// `process`, and an app node -- and both are held to the same two spellings:
/// `true` or `false`. Declared here rather than in either of them because a
/// second statement of it would be a second default, and the default is the
/// whole of the argument: a part of the control system that restarts under
/// load is worse than one that stays stopped, the second being obviously
/// broken. So a file that says nothing says `Never`, and saying otherwise
/// takes the word `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Restart {
    /// Leave it stopped and refuse the link. What `false` says, and what a
    /// file that says nothing about it means.
    Never,
    /// Start it again whenever it stops, which is what `true` says.
    WhenItStops,
}

impl Restart {
    /// Reads what a `restart` attribute says.
    ///
    /// The one place the two spellings are read: an app node and a `process`
    /// computation take the same attribute, and two readings of it would be
    /// two answers on the day one of them learned a third spelling.
    ///
    /// Nothing else is accepted, a number of times included. A bound on the
    /// restarts is a thing somebody would have to choose, and a configuration
    /// that chose one would be a configuration saying how long to go on
    /// failing -- where what is wanted of this attribute is an answer to
    /// "should it come back at all".
    ///
    /// An empty value is a file that says nothing, which is what the editor
    /// writes when somebody empties the field: a cleared box should leave the
    /// node as it was before anybody typed in it, not make it faulty.
    ///
    /// # Arguments
    ///
    /// * `said` - The attribute as the file wrote it, `None` for a file that
    ///            did not write it at all.
    ///
    /// # Returns
    ///
    /// [`Restart::WhenItStops`] for `true`, and [`Restart::Never`] for
    /// `false`, an empty value or none.
    ///
    /// # Errors
    ///
    /// A message naming the attribute for any other value.
    pub fn of(said: Option<&str>) -> Result<Restart, String> {
        match said {
            None | Some("") | Some("false") => Ok(Restart::Never),
            Some("true") => Ok(Restart::WhenItStops),
            Some(other) => Err(format!(
                "restart: \"{other}\" is neither \"true\" nor \"false\""
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Restart;

    /// Whether a program comes back is `true` or `false` as written; a
    /// space around either is refused, not trimmed away.
    #[test]
    fn restart_is_read_as_written() {
        assert_eq!(Restart::of(Some("true")), Ok(Restart::WhenItStops));
        assert_eq!(Restart::of(Some("false")), Ok(Restart::Never));
        for wrong in [" true", "false ", "TRUE"] {
            assert!(Restart::of(Some(wrong)).is_err(), "{wrong:?} was read");
        }
    }
}
