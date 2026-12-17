//! Reading one configuration file, in two layers.
//!
//! The lower layer is a set of callbacks for each language: [`yaml::Handler`]
//! for a `.ytcs` file and [`xml::Handler`] for a `.xtcs`. A reader --
//! [`yaml::parse`] or [`xml::parse`] -- reads the file, checks its shape, and
//! calls the handler once for each thing the file holds, bottom-up: it reads
//! a thing's words and everything inside it, calling the handler for each of
//! those first, then calls the handler for the thing itself with
//! what the handler made of each part. A node's callback is given its name,
//! its attributes and its links; the callback for the type the node is
//! written under is given what the handler made of each of its nodes; and
//! the file's callback is given what was made of each section. Each
//! associated type of a handler is what it makes of that kind of thing, so
//! a program can build whatever it wants from a file -- a count, an index of
//! names, a structure of its own -- and need not build the tree at all.
//!
//! The upper layer is the tree: [`yaml::Tree`] and [`xml::Tree`] are the
//! library's own handlers, which make a [`GraphFile`], and [`parse`] reads
//! either language through the right one. Every program reads a configuration
//! that way -- through [`super::read_one`] and [`super::Graph::load`] -- so the
//! tree a program is given is the one a handler of its own would be given
//! the parts of.
//!
//! Two sets of callbacks and not one, because the two languages are not
//! spelled alike and a reader of each has things to say that the other does
//! not. A YAML section is a list of mappings, each keyed `type i2c`; an XML
//! section is an element of `<type name="i2c">` elements. A YAML list is a
//! sequence; an XML list is an element repeated. A YAML reader knows where it
//! is by a path of keys, which its errors carry; an XML reader knows the line
//! and column of each element, and its parts carry them. What the two have in
//! common is what they mean, and that is the [`GraphFile`] both trees make,
//! which `make comparespellings` holds the shipped pairs to.
//!
//! What a file must say to be read at all -- a node's name, a type its
//! section holds, a sink's names being words -- is checked by the reader, in
//! the functions below, which both readers call: so a handler is given only
//! parts that are well formed, and the two languages refuse the same things
//! in the same words. Whether a configuration can be flown is another
//! question, which [`super::Graph::check`] answers of the whole.

pub mod xml;
pub mod yaml;

use std::collections::BTreeMap;

use super::parameters::Parameter;
use super::{GraphFile, Node, NodeFile, PartOf, Placed};
use crate::endpoint_config::Scalar;
use crate::format::ConfigFormat;
use crate::TcsResult;

/// Reads one configuration file into its tree, in whichever language it is
/// written.
///
/// # Arguments
///
/// * `format` - The file's language.
/// * `text`   - The file's text.
///
/// # Returns
///
/// What the file says.
///
/// # Errors
///
/// [`crate::TcsError::Yaml`], which carries the path of keys and the line,
/// or [`crate::TcsError::Xml`], which carries the line and column, for
/// whatever the reader refuses.
pub fn parse(format: ConfigFormat, text: &str) -> TcsResult<GraphFile> {
    match format {
        ConfigFormat::Yaml => yaml::parse(text, &mut yaml::Tree),
        ConfigFormat::Xml => xml::parse(text, &mut xml::Tree),
    }
}

/// The sections a configuration file may have, in the order it is written.
pub const SECTIONS: &[&str] = &[
    "description",
    "include",
    "exports",
    "tcspecial",
    "device_groups",
    "gateways",
    "vehicle",
    "devices",
    "commands",
    "tcs-cfge",
];

/// The terminals an included file's exports list nodes under.
pub const TERMINALS: &[&str] = &["world-in", "world-out", "moc-in", "moc-out"];

/// Says what to tell a file about a section it may not have.
///
/// A section a configuration file used to have is told where its contents
/// have moved; anything else is told the sections there are, and the
/// spelling of one where it wrote hyphens for underscores or the other way
/// round.
///
/// # Arguments
///
/// * `key` - The section, as the file wrote it.
///
/// # Returns
///
/// The message.
pub(crate) fn unknown_section(key: &str) -> String {
    if let Some(moved) = moved_section(key) {
        return format!("there is no {key} section any more -- {moved}");
    }
    let hint = super::spelled(key, |other| SECTIONS.contains(&other))
        .map(|hint| format!(" ({hint})"))
        .unwrap_or_default();
    format!(
        "{key} is not a section of a configuration{hint}: the sections are \
         {}",
        SECTIONS.join(", ")
    )
}

/// Says where the contents of a section a file used to have went.
///
/// # Arguments
///
/// * `key` - The section, as the file wrote it.
///
/// # Returns
///
/// Where they are now, or `None` for a word that never was a section.
fn moved_section(key: &str) -> Option<&'static str> {
    match key {
        "nodes" => Some(
            "a node is written under gateways, vehicle or devices, \
             according to what it is",
        ),
        "links" => Some(
            "a link is an attribute of the node it leaves, named after the \
             data source it leaves by: `world-out: [k_1.reading]`",
        ),
        "groups" => Some("groups are now device_groups"),
        _ => None,
    }
}

/// Says what to tell a file that writes a section twice.
///
/// # Arguments
///
/// * `key` - The section.
///
/// # Returns
///
/// The message.
pub(crate) fn section_twice(key: &str) -> String {
    format!(
        "the {key} section is written twice: a file has one, with everything \
         of that section in it"
    )
}

/// Says what to tell exports that name something not a terminal.
///
/// # Arguments
///
/// * `key` - What they named.
///
/// # Returns
///
/// The message, with the spelling of the terminal it looks like.
pub(crate) fn not_a_terminal(key: &str) -> String {
    let hint = super::spelled(key, |other| TERMINALS.contains(&other))
        .map(|hint| format!(" ({hint})"))
        .unwrap_or_default();
    format!(
        "exports lists nodes under the terminals {}, and {key} is not one \
         of them{hint}",
        TERMINALS.join(", ")
    )
}

/// Takes an include's two words, refusing one without both.
///
/// # Arguments
///
/// * `name` - The subdiagram's name, if the include gave one.
/// * `path` - The file's path, if it gave one.
///
/// # Returns
///
/// The name and the path.
///
/// # Errors
///
/// A message saying which is missing.
pub(crate) fn include_of(
    name: Option<String>,
    path: Option<String>,
) -> Result<(String, String), String> {
    match (name, path) {
        (Some(name), Some(path)) => Ok((name, path)),
        (name, path) => {
            let what = match (name, path) {
                (Some(name), None) => {
                    format!("the subdiagram \"{name}\" has no path")
                }
                (None, Some(path)) => {
                    format!("the include of \"{path}\" has no name")
                }
                _ => "an include has neither name nor path".to_string(),
            };
            Err(format!(
                "{what}: an include names its subdiagram and gives its path"
            ))
        }
    }
}

/// Says what to tell an include written as a bare path, as they once were.
///
/// # Arguments
///
/// * `path` - The path it gave.
///
/// # Returns
///
/// The message, giving both languages' spelling.
pub(crate) fn bare_include(path: &str) -> String {
    format!(
        "the include \"{path}\" is a bare path: an include names its \
         subdiagram and gives its path, `- subdiagram: <name>` with \
         `path: {path}` under it, or in XML \
         <include name=\"<name>\" path=\"{path}\"/>"
    )
}

/// Takes one name a node lists under one of its sinks.
///
/// A name is a word: no dot, which is what parts it from its node in a
/// destination, and no comma or space, which would make one name read as
/// several. `true` and `false` are refused, saying what the field holds now:
/// a sink said whether a line arrived there once, and a file written then
/// would otherwise list a name nobody meant.
///
/// # Arguments
///
/// * `sink` - The sink, `world-in` or `moc-in`.
/// * `name` - The name, as written.
///
/// # Returns
///
/// The name, trimmed.
///
/// # Errors
///
/// A message for a boolean or for something that is not a word.
pub(crate) fn sink_name(sink: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name == "true" || name == "false" {
        return Err(format!(
            "{sink}: \"{name}\" is a name for where a line may arrive here, \
             not whether one does: list the names, as `{sink}: [readings]`, \
             and write each link to one of them, as `<node>.readings`"
        ));
    }
    if name.is_empty() || name.contains(['.', ',', ' ']) {
        return Err(format!(
            "{sink}: \"{name}\" is not a name. A name is one word, with no \
             dot, comma or space in it: a link is written to it as \
             `<node>.<name>`, and the dot is what parts the two"
        ));
    }
    Ok(name.to_string())
}

/// Refuses a value with a space, a tab or a line break before or after it.
///
/// A value is read exactly as written, in YAML and in XML alike, and is not
/// trimmed: `" 1000"` in quotes, or `<port> 1000 </port>`, says something
/// the writer may not have meant, and which of the two readings was meant
/// cannot be told. A description is prose and is trimmed instead; it does
/// not come here.
///
/// Public so that tcs-cfge refuses a value typed with a space around it
/// by the same rule, rather than writing a file it then cannot read.
///
/// # Arguments
///
/// * `what` - What the value is, for the message: an attribute's name.
/// * `text` - The value, as written.
///
/// # Errors
///
/// A message naming the value and saying how to write it.
pub fn untrimmed(what: &str, text: &str) -> Result<(), String> {
    if text.trim() == text {
        return Ok(());
    }
    if text.trim().is_empty() {
        return Err(format!(
            "{what}: \"{}\" has nothing in it but space: give it a value, \
             or leave it empty",
            text.escape_debug()
        ));
    }
    Err(format!(
        "{what}: \"{}\" has a space, a tab or a line break around it; \
         take it out, as \"{}\"",
        text.escape_debug(),
        text.trim()
    ))
}

/// Says what to tell a destination written as an entry with words in it, as
/// a destination was once written: `{ target: gateway }`.
///
/// # Arguments
///
/// * `said` - The first word the entry said.
///
/// # Returns
///
/// The message.
pub(crate) fn destination_entry(said: &str) -> String {
    format!(
        "a link is written as the node it reaches and the name it arrives \
         there by, separated by a dot -- `zone_temp.in0` -- and not as an \
         entry saying `{said}`: write the entry as that one line"
    )
}

/// What a destination with nothing in it is told.
pub(crate) const NO_DESTINATION: &str = "a destination is the node a line \
     reaches and the name it arrives by, `node.name`";

/// Takes one entry of a listed attribute -- see [`super::LISTED`] -- refusing
/// one with commas between alternatives, which are entries of their own.
///
/// # Arguments
///
/// * `who`       - The node, as a message names it.
/// * `attribute` - The attribute.
/// * `value`     - The entry, as written.
///
/// # Returns
///
/// The entry, trimmed.
///
/// # Errors
///
/// A message for an entry holding several.
pub(crate) fn listed_entry(
    who: &str,
    attribute: &str,
    value: &str,
) -> Result<String, String> {
    if super::entries(value).len() > 1 {
        return Err(format!(
            "{who} writes the {attribute} {:?} as one value with commas \
             between them: write each as an entry of its own -- a YAML list, \
             or one <{attribute}> element for each",
            value.trim()
        ));
    }
    Ok(value.trim().to_string())
}

/// Names a node for a message: by its name where it has been read, and by
/// its type before.
///
/// # Arguments
///
/// * `name`      - Its name, if read yet.
/// * `node_type` - Its type.
///
/// # Returns
///
/// `"temp_1"` or `a i2c node`.
pub(crate) fn who(name: Option<&str>, node_type: &str) -> String {
    match name {
        Some(name) => format!("\"{name}\""),
        None => format!("a {node_type} node"),
    }
}

/// What a node that says a type of its own is told.
///
/// # Arguments
///
/// * `who` - The node, as [`who`] names it.
///
/// # Returns
///
/// The message.
pub(crate) fn own_type(who: &str) -> String {
    format!(
        "{who} says a type of its own: a node's type is the type it is \
         written under, and it says none itself"
    )
}

/// What a node that says where it was drawn is told: a position is the
/// editor's own and lives in the `tcs-cfge` section at the end of the file.
pub(crate) const POSITION_ON_NODE: &str = "a node's position is not written \
     on the node any more: it is in the tcs-cfge section at the end of the \
     file, as `- { node: <node>, x: <x>, y: <y> }`";

/// What a vote that says its inputs is told: they are the names under its
/// world-in now, one list of them, where the links to them are written to.
///
/// # Arguments
///
/// * `who` - The node, as [`who`] names it.
///
/// # Returns
///
/// The message.
pub(crate) fn inputs_said(who: &str) -> String {
    format!(
        "{who} says inputs, which are the names under its world-in now: \
         write `world-in: [in0, in1, in2]` and take inputs out"
    )
}

/// Reads one coordinate of a node's place in the editor's section.
///
/// # Arguments
///
/// * `name` - The node.
/// * `axis` - `x` or `y`.
/// * `text` - The coordinate, as written.
///
/// # Returns
///
/// The coordinate.
///
/// # Errors
///
/// A message for anything but a whole number.
pub(crate) fn coordinate(
    name: &str,
    axis: &str,
    text: &str,
) -> Result<i32, String> {
    text.trim().parse().map_err(|_| {
        format!(
            "\"{name}\" is placed at {axis} \"{text}\", which is not a whole \
             number"
        )
    })
}

/// What an entry of the editor's section that says again what one before it
/// said is told.
///
/// # Arguments
///
/// * `what` - The list, `nodes` or `set-aside`.
/// * `name` - The node the two entries name.
///
/// # Returns
///
/// The message.
pub(crate) fn entry_twice(what: &str, name: &str) -> String {
    format!("{what} names \"{name}\" twice with nothing to choose between them")
}

/// What a type written twice in one section is told.
///
/// # Arguments
///
/// * `node_type` - The type.
/// * `section`   - The section's name.
///
/// # Returns
///
/// The message.
pub(crate) fn type_twice(node_type: &str, section: &str) -> String {
    format!(
        "type {node_type} is written twice in {section}: put its nodes under \
         one"
    )
}

/// The kind of a type whose nodes are hardware, which are written under
/// their makers and parts; `None` for any other type.
///
/// # Arguments
///
/// * `node_type` - The type.
///
/// # Returns
///
/// The kind, where it is hardware's.
pub(crate) fn hardware_kind(node_type: &str) -> Option<crate::types::DHType> {
    crate::types::DHType::from_spelling(node_type)
        .filter(|kind| kind.is_hardware())
}

/// "a" or "an" for a type, for a sentence naming it: "an i2c node".
///
/// # Arguments
///
/// * `node_type` - The type.
///
/// # Returns
///
/// The article a kind of device takes, and "a" for any other type.
pub(crate) fn article(node_type: &str) -> &'static str {
    crate::types::DHType::from_spelling(node_type)
        .map_or("a", |kind| kind.article())
}

/// One node as a file states it, in neither language's terms: what each
/// tree makes a [`NodeFile`] of.
pub(crate) struct NodeSaid {
    /// The node's name.
    pub name: String,
    /// Its type, as the group it is written under says.
    pub node_type: String,
    /// The maker and part it is written under, for a hardware node.
    pub part: Option<PartOf>,
    /// The datasheet its part's entry gives, where it gives one.
    pub datasheet: Option<String>,
    /// The device group it is read with, if any.
    pub group: Option<String>,
    /// Its attributes, other than the listed ones, each said once.
    pub attributes: Vec<(String, Scalar)>,
    /// Its listed attributes, each with its entries.
    pub listed: Vec<(String, Vec<String>)>,
    /// Where its `world-out` sends.
    pub world_out: Vec<String>,
    /// Where its `moc-out` sends.
    pub moc_out: Vec<String>,
    /// The names under its `world-in`.
    pub world_in: Vec<String>,
    /// The names under its `moc-in`.
    pub moc_in: Vec<String>,
}

/// Makes the model's node of a node as a file states it.
///
/// A listed attribute is held as one value, its entries joined by commas,
/// which is what a node's attribute is and what the editor shows: the commas
/// are between parts, where none can be otherwise, so
/// `crate::trigger::sequences_of` splits them back apart exactly. And a
/// vote is over the inputs its world-in names, which a consolidator puts
/// together and each computation reads them from: one list, in the file,
/// and the model's `inputs` made from it here and nowhere else. See
/// `crate::node::vehicle::compute::params_of`.
///
/// # Arguments
///
/// * `said` - The node.
///
/// # Returns
///
/// The node, with its links and its sinks' names.
pub(crate) fn node_file(said: NodeSaid) -> NodeFile {
    let mut attributes: BTreeMap<String, Scalar> =
        said.attributes.into_iter().collect();
    for (attribute, each) in said.listed {
        attributes.insert(attribute, Scalar::of(each.join(", ")));
    }
    let votes = attributes.get("function").is_some_and(|function| {
        crate::node::vehicle::compute::names_its_inputs(function.as_str())
    });
    if said.node_type == "compute" && votes && !said.world_in.is_empty() {
        attributes
            .insert("inputs".to_string(), Scalar::of(said.world_in.join(",")));
    }
    NodeFile {
        node: Node {
            name: said.name,
            node_type: said.node_type,
            group: said.group,
            attributes,
        },
        part: said.part,
        datasheet: said.datasheet,
        world_out: said.world_out,
        moc_out: said.moc_out,
        world_in: said.world_in,
        moc_in: said.moc_in,
    }
}

/// Makes the model's `tcspecial` section of its entries.
///
/// # Arguments
///
/// * `entries` - Each entry's name and what it says, each name once.
///
/// # Returns
///
/// The section, by name.
pub(crate) fn tcspecial_of(
    entries: Vec<(String, Parameter)>,
) -> BTreeMap<String, Parameter> {
    entries.into_iter().collect()
}

/// Makes the model's place of a node in the editor's section.
///
/// # Arguments
///
/// * `name` - The node.
/// * `x`    - Where across.
/// * `y`    - Where down.
///
/// # Returns
///
/// The place.
pub(crate) fn placed(name: String, x: i32, y: i32) -> Placed {
    Placed { name, x, y }
}

#[cfg(test)]
mod tests;
