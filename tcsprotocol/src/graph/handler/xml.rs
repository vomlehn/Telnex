//! Reading a `.xtcs` file through callbacks shaped to XML.
//!
//! XML says everything with elements, attributes and text, and a
//! configuration's XML spelling is those put together in one shape: a
//! `<configuration>` element of sections; a section an element of `<type
//! name="i2c">` elements, each holding its nodes; a node an element named
//! for its section, `<device name="temp_1">`, holding an element for each
//! attribute, link and sink name, with the value as its text. A list is an
//! element repeated. [`parse`] reads that shape from the parser's events,
//! and calls a [`Handler`] for each thing it holds, bottom-up; [`Tree`] is
//! the handler that makes the [`GraphFile`] every program reads.
//!
//! Each part a callback is given says where its element starts, and a
//! refusal -- the reader's or a handler's -- is reported at the line and
//! column of the element it is about, which [`TcsError::Xml`] carries.

use std::collections::{BTreeMap, BTreeSet};

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::XmlVersion;

use super::super::grouped::{type_of_section, Typed};
use super::super::parameters::Parameter;
use super::super::{
    exports::Exports, record_text, recorded, Aside, CommandBinding, GraphFile,
    Group, Include, NodeFile, PartOf, Placed, Section, TcsCfge, LISTED,
};
use super::{
    article, bare_include, coordinate, destination_entry, entry_twice,
    hardware_kind, include_of, inputs_said, listed_entry, node_file,
    not_a_terminal, own_type, section_twice, sink_name, tcspecial_of,
    type_twice, unknown_section, untrimmed, who, NodeSaid, NO_DESTINATION,
    POSITION_ON_NODE,
};
use crate::endpoint_config::Scalar;
use crate::format::line_and_column;
use crate::node::chip;
use crate::{TcsError, TcsResult};

/// What a callback returns: what the handler made of a thing, or why it
/// refuses the file, in words the reader puts the line and column beside.
pub type Made<T> = Result<T, String>;

/// Where an element starts in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    /// The line, counted from one.
    pub line: usize,
    /// The column of its `<`, counted in characters from one.
    pub column: usize,
}

/// One callback for each thing an XML configuration file holds.
///
/// Each associated type is what the handler makes of such a thing, and the
/// callback makes it from the thing's parts: its element's attributes and
/// text, and what the handler made of each element inside it, which were
/// handed to their own callbacks first. A type a handler has no use for can
/// be `()`. A callback that returns an error stops the reading, and
/// [`parse`] returns it, at the element the parts came from.
pub trait Handler {
    /// What an `<include>` is made into.
    type Include;
    /// What `<exports>` is made into.
    type Exports;
    /// What one element of `<tcspecial>` is made into.
    type Setting;
    /// What a `<device_groups>` is made into.
    type Group;
    /// What a node is made into.
    type Node;
    /// What a `<type>` of a node section is made into.
    type Typed;
    /// What a `<commands>` is made into.
    type Command;
    /// What a `<node>` of the editor's `<nodes>` is made into.
    type Placed;
    /// What a `<node>` of the editor's `<set-aside>` is made into.
    type Aside;
    /// What `<tcs-cfge>` is made into.
    type Editor;
    /// What the whole `<configuration>` is made into.
    type File;

    /// Makes something of an `<include>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its two attributes.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn include(&mut self, parts: IncludeParts) -> Made<Self::Include>;

    /// Makes something of `<exports>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - The text of each element it holds, by terminal.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn exports(&mut self, parts: ExportsParts) -> Made<Self::Exports>;

    /// Makes something of one element of `<tcspecial>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its name and its text or elements.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn setting(&mut self, parts: SettingParts) -> Made<Self::Setting>;

    /// Makes something of a `<device_groups>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - The text of its two elements.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn group(&mut self, parts: GroupParts) -> Made<Self::Group>;

    /// Makes something of a node.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its element, read.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn node(&mut self, parts: NodeParts) -> Made<Self::Node>;

    /// Makes something of a `<type>` of a node section.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its name and what was made of each node in it.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn typed(&mut self, parts: TypedParts<Self>) -> Made<Self::Typed>;

    /// Makes something of a `<commands>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - The text of its two elements.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn command(&mut self, parts: CommandParts) -> Made<Self::Command>;

    /// Makes something of a `<node>` of the editor's `<nodes>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its three attributes.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn placed(&mut self, parts: PlacedParts) -> Made<Self::Placed>;

    /// Makes something of a `<node>` of the editor's `<set-aside>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its two attributes.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn aside(&mut self, parts: AsideParts) -> Made<Self::Aside>;

    /// Makes something of `<tcs-cfge>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - What was made of each element of its two lists.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn editor(&mut self, parts: EditorParts<Self>) -> Made<Self::Editor>;

    /// Makes something of the whole `<configuration>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its attributes, and what was made of each section.
    ///
    /// # Returns
    ///
    /// What the handler makes of it, which [`parse`] returns.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn file(&mut self, parts: FileParts<Self>) -> Made<Self::File>;
}

/// An `<include name="zone" path="../zone"/>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncludeParts {
    /// The `name` attribute: the subdiagram's name.
    pub name: String,
    /// The `path` attribute: the file's path from this file's directory,
    /// without its extension.
    pub path: String,
    /// Where the element starts.
    pub at: Position,
}

/// `<exports>`: the text of each element it holds, under each terminal's
/// element name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportsParts {
    /// Each `<world-in>`'s text.
    pub world_in: Vec<String>,
    /// Each `<world-out>`'s text.
    pub world_out: Vec<String>,
    /// Each `<moc-in>`'s text.
    pub moc_in: Vec<String>,
    /// Each `<moc-out>`'s text.
    pub moc_out: Vec<String>,
    /// Where `<exports>` starts.
    pub at: Position,
}

/// What one element of `<tcspecial>` holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    /// Text: `<gateway>radio</gateway>`.
    Text(Scalar),
    /// Elements, each with text and each name once: `<beacon>` holding
    /// `<send>` and the rest.
    Elements(Vec<(String, Scalar)>),
}

/// One element of `<tcspecial>`.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingParts {
    /// The element's name.
    pub element: String,
    /// What it holds.
    pub value: Setting,
    /// Where it starts.
    pub at: Position,
}

/// A `<device_groups>`, which is one group: its `<name>` and
/// `<polling_interval>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupParts {
    /// The `<name>`'s text.
    pub name: String,
    /// The `<polling_interval>`'s text, as written.
    pub polling_interval: String,
    /// Where it starts.
    pub at: Position,
}

/// A node: an element named for its section in a `<type>`,
/// `<device name="temp_1">`, and the elements it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeParts {
    /// The section it is written in.
    pub section: Section,
    /// The maker and part it is written under, for a hardware node: the
    /// layers between its type and it. `None` for any other node.
    pub part: Option<PartOf>,
    /// The datasheet its part's element gives, `<part name="unk-1"
    /// datasheet="...">`, where it gives one: see
    /// [`chip::datasheet_refused`].
    pub datasheet: Option<String>,
    /// Its type, from the `<type>` it is in.
    pub node_type: String,
    /// The `name` attribute, trimmed.
    pub name: String,
    /// The `<group>`'s text, trimmed, if it has one.
    pub group: Option<String>,
    /// Every other element with text, in the order written: the node's
    /// attributes.
    pub attributes: Vec<(String, Scalar)>,
    /// Each listed attribute -- see [`LISTED`] -- with the text of each of
    /// its elements, in the order written.
    pub listed: Vec<(String, Vec<String>)>,
    /// Each `<world-out>`'s text: the `node.name` a reading goes to.
    pub world_out: Vec<String>,
    /// Each `<moc-out>`'s text.
    pub moc_out: Vec<String>,
    /// Each `<world-in>`'s text: a name a groundward line may arrive by.
    pub world_in: Vec<String>,
    /// Each `<moc-in>`'s text.
    pub moc_in: Vec<String>,
    /// Where the node's element starts.
    pub at: Position,
}

/// A `<type name="i2c">` of a node section, and its nodes.
pub struct TypedParts<H: Handler + ?Sized> {
    /// The section it is in.
    pub section: Section,
    /// The `name` attribute: the type.
    pub name: String,
    /// What was made of each node, in the order written.
    pub nodes: Vec<H::Node>,
    /// Where it starts.
    pub at: Position,
}

/// A `<commands>`, which is one binding: its `<from>` and `<sets>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandParts {
    /// The `<from>`'s text: the gateway node the command arrives on.
    pub from: String,
    /// The `<sets>`'s text: `node.attribute`.
    pub sets: String,
    /// Where it starts.
    pub at: Position,
}

/// A `<node name="temp_1" x="34" y="34"/>` of the editor's `<nodes>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedParts {
    /// The `name` attribute.
    pub name: String,
    /// The `x` attribute, read.
    pub x: i32,
    /// The `y` attribute, read.
    pub y: i32,
    /// Where it starts.
    pub at: Position,
}

/// A `<node name="s" concern="unread"/>` of the editor's `<set-aside>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsideParts {
    /// The `name` attribute.
    pub name: String,
    /// The `concern` attribute.
    pub concern: String,
    /// Where it starts.
    pub at: Position,
}

/// `<tcs-cfge>`.
pub struct EditorParts<H: Handler + ?Sized> {
    /// What was made of each `<node>` of `<nodes>`.
    pub nodes: Vec<H::Placed>,
    /// What was made of each `<node>` of `<set-aside>`.
    pub set_aside: Vec<H::Aside>,
    /// Where it starts.
    pub at: Position,
}

/// The `<configuration>` element: its attributes and its sections.
pub struct FileParts<H: Handler + ?Sized> {
    /// The `xmlns:xsi` attribute, which binds the schema namespace.
    pub xml_schema_namespace: Option<String>,
    /// The `xsi:noNamespaceSchemaLocation` attribute: the schema.
    pub xml_schema_location: Option<String>,
    /// The `<description>`'s text, trimmed.
    pub description: Option<String>,
    /// What was made of each `<include>`.
    pub include: Vec<H::Include>,
    /// What was made of `<exports>`, where the file has it.
    pub exports: Option<H::Exports>,
    /// What was made of each element of `<tcspecial>`, where the file has
    /// it.
    pub tcspecial: Option<Vec<H::Setting>>,
    /// What was made of each `<device_groups>`.
    pub device_groups: Vec<H::Group>,
    /// What was made of each `<type>` of `<gateways>`.
    pub gateways: Vec<H::Typed>,
    /// What was made of each `<type>` of `<vehicle>`.
    pub vehicle: Vec<H::Typed>,
    /// What was made of each `<type>` of `<devices>`.
    pub devices: Vec<H::Typed>,
    /// What was made of each `<commands>`.
    pub commands: Vec<H::Command>,
    /// What was made of `<tcs-cfge>`, where the file has it.
    pub editor: Option<H::Editor>,
    /// Where `<configuration>` starts.
    pub at: Position,
}

impl<H: Handler + ?Sized> TypedParts<H> {
    /// Gives the same parts as another handler's, one that makes
    /// a type's nodes as this one does: so a handler can hand its parts on
    /// to another, as [`Observing`] hands them to [`Tree`].
    ///
    /// # Returns
    ///
    /// The parts, unchanged.
    pub fn retyped<G: Handler<Node = H::Node> + ?Sized>(self) -> TypedParts<G> {
        TypedParts {
            section: self.section,
            name: self.name,
            nodes: self.nodes,
            at: self.at,
        }
    }
}

impl<H: Handler + ?Sized> EditorParts<H> {
    /// Gives the same parts as another handler's, one that makes
    /// the editor's places and concerns as this one does: so a handler can hand
    /// its parts on
    /// to another, as [`Observing`] hands them to [`Tree`].
    ///
    /// # Returns
    ///
    /// The parts, unchanged.
    pub fn retyped<
        G: Handler<Placed = H::Placed, Aside = H::Aside> + ?Sized,
    >(
        self,
    ) -> EditorParts<G> {
        EditorParts {
            nodes: self.nodes,
            set_aside: self.set_aside,
            at: self.at,
        }
    }
}

impl<H: Handler + ?Sized> FileParts<H> {
    /// Gives the same parts as another handler's, one that makes
    /// the file's sections as this one does: so a handler can hand its parts on
    /// to another, as [`Observing`] hands them to [`Tree`].
    ///
    /// # Returns
    ///
    /// The parts, unchanged.
    pub fn retyped<
        G: Handler<
                Include = H::Include,
                Exports = H::Exports,
                Setting = H::Setting,
                Group = H::Group,
                Typed = H::Typed,
                Command = H::Command,
                Editor = H::Editor,
            > + ?Sized,
    >(
        self,
    ) -> FileParts<G> {
        FileParts {
            xml_schema_namespace: self.xml_schema_namespace,
            xml_schema_location: self.xml_schema_location,
            description: self.description,
            include: self.include,
            exports: self.exports,
            tcspecial: self.tcspecial,
            device_groups: self.device_groups,
            gateways: self.gateways,
            vehicle: self.vehicle,
            devices: self.devices,
            commands: self.commands,
            editor: self.editor,
            at: self.at,
        }
    }
}

/// Reads an XML configuration file through a handler.
///
/// # Arguments
///
/// * `text`    - The file's text.
/// * `handler` - What is called for each thing the file holds.
///
/// # Returns
///
/// What the handler made of the file.
///
/// # Errors
///
/// [`TcsError::Xml`], with the line and column, for text that is not XML, a
/// file not in a configuration's shape, and a handler's refusal.
pub fn parse<H: Handler>(text: &str, handler: &mut H) -> TcsResult<H::File> {
    let mut reader = Reader::new(text);
    reader.file(handler).map_err(|fail| failed(text, fail))
}

/// Turns the reader's refusal into the error a parse returns.
///
/// # Arguments
///
/// * `text` - The file's text, which the offset is into.
/// * `fail` - The refusal.
///
/// # Returns
///
/// [`TcsError::Xml`], with the line and column.
pub(crate) fn failed(text: &str, fail: Fail) -> TcsError {
    let (line, column) = line_and_column(text, fail.offset);
    TcsError::Xml {
        error: quick_xml::DeError::Custom(fail.why),
        line,
        column,
    }
}

/// The handler that makes the tree every program reads: a [`GraphFile`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Tree;

impl Handler for Tree {
    type Include = Include;
    type Exports = Exports;
    type Setting = (String, Parameter);
    type Group = Group;
    type Node = NodeFile;
    type Typed = Typed;
    type Command = CommandBinding;
    type Placed = Placed;
    type Aside = Aside;
    type Editor = TcsCfge;
    type File = GraphFile;

    /// Makes an include, which no subdiagram has written yet.
    fn include(&mut self, parts: IncludeParts) -> Made<Include> {
        Ok(Include {
            name: parts.name,
            path: parts.path,
            within: None,
        })
    }

    /// Makes the exports, list for list.
    fn exports(&mut self, parts: ExportsParts) -> Made<Exports> {
        Ok(Exports {
            world_in: parts.world_in,
            world_out: parts.world_out,
            moc_in: parts.moc_in,
            moc_out: parts.moc_out,
        })
    }

    /// Makes an entry of the section: a value, or a subsection of them.
    fn setting(&mut self, parts: SettingParts) -> Made<(String, Parameter)> {
        let value = match parts.value {
            Setting::Text(value) => Parameter::Value(value),
            Setting::Elements(values) => {
                Parameter::Group(values.into_iter().collect())
            }
        };
        Ok((parts.element, value))
    }

    /// Makes a device group.
    fn group(&mut self, parts: GroupParts) -> Made<Group> {
        Ok(Group {
            name: parts.name,
            polling_interval: parts.polling_interval,
        })
    }

    /// Makes the model's node: see `node_file`.
    fn node(&mut self, parts: NodeParts) -> Made<NodeFile> {
        Ok(node_file(NodeSaid {
            name: parts.name,
            node_type: parts.node_type,
            part: parts.part,
            datasheet: parts.datasheet,
            group: parts.group,
            attributes: parts.attributes,
            listed: parts.listed,
            world_out: parts.world_out,
            moc_out: parts.moc_out,
            world_in: parts.world_in,
            moc_in: parts.moc_in,
        }))
    }

    /// Makes a type's group of nodes.
    fn typed(&mut self, parts: TypedParts<Self>) -> Made<Typed> {
        Ok(Typed {
            node_type: parts.name,
            nodes: parts.nodes,
        })
    }

    /// Makes a command binding.
    fn command(&mut self, parts: CommandParts) -> Made<CommandBinding> {
        Ok(CommandBinding {
            from: parts.from,
            sets: parts.sets,
        })
    }

    /// Makes a node's place.
    fn placed(&mut self, parts: PlacedParts) -> Made<Placed> {
        Ok(super::placed(parts.name, parts.x, parts.y))
    }

    /// Makes a concern set aside.
    fn aside(&mut self, parts: AsideParts) -> Made<Aside> {
        Ok(Aside {
            node: parts.name,
            concern: parts.concern,
        })
    }

    /// Makes the editor's section.
    fn editor(&mut self, parts: EditorParts<Self>) -> Made<TcsCfge> {
        Ok(TcsCfge {
            nodes: parts.nodes,
            set_aside: parts.set_aside,
        })
    }

    /// Makes the file.
    fn file(&mut self, parts: FileParts<Self>) -> Made<GraphFile> {
        Ok(GraphFile {
            description: parts.description,
            xml_schema_namespace: parts.xml_schema_namespace,
            xml_schema_location: parts.xml_schema_location,
            include: parts.include,
            exports: parts.exports,
            tcspecial: parts.tcspecial.map(tcspecial_of),
            device_groups: parts.device_groups,
            gateways: parts.gateways,
            vehicle: parts.vehicle,
            devices: parts.devices,
            commands: parts.commands,
            tcs_cfge: parts.editor,
        })
    }
}

/// Callbacks that see each thing as [`Tree`] makes it, inner things before
/// the things that hold them. Each does nothing unless overridden, so an
/// observer implements only those it needs; [`Observing`] reads with one.
pub trait Observer {
    /// Sees an include, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn include(&mut self, v: &Include, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees the exports, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn exports(&mut self, v: &Exports, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees an entry of the `tcspecial` section, its key and value, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn setting(&mut self, v: &(String, Parameter), at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees a device group, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn group(&mut self, v: &Group, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees a node, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn node(&mut self, v: &NodeFile, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees a type's group of nodes, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn typed(&mut self, v: &Typed, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees a command binding, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn command(&mut self, v: &CommandBinding, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees a node's place in the editor, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn placed(&mut self, v: &Placed, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees a concern the editor sets aside, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn aside(&mut self, v: &Aside, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees the editor's section, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn editor(&mut self, v: &TcsCfge, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees the whole file, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn file(&mut self, v: &GraphFile, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }
}

/// The handler that makes the tree, as [`Tree`] does, and shows each thing
/// to an [`Observer`] as it is made.
#[derive(Debug, Clone, Default)]
pub struct Observing<O: Observer>(
    /// The observer.
    pub O,
);

impl<O: Observer> Handler for Observing<O> {
    type Include = Include;
    type Exports = Exports;
    type Setting = (String, Parameter);
    type Group = Group;
    type Node = NodeFile;
    type Typed = Typed;
    type Command = CommandBinding;
    type Placed = Placed;
    type Aside = Aside;
    type Editor = TcsCfge;
    type File = GraphFile;

    /// Makes an include as [`Tree`] does, and shows it to the observer.
    fn include(&mut self, parts: IncludeParts) -> Made<Include> {
        let at = parts.at;
        let v = Tree.include(parts)?;
        self.0.include(&v, at)?;
        Ok(v)
    }

    /// Makes the exports as [`Tree`] does, and shows it to the observer.
    fn exports(&mut self, parts: ExportsParts) -> Made<Exports> {
        let at = parts.at;
        let v = Tree.exports(parts)?;
        self.0.exports(&v, at)?;
        Ok(v)
    }

    /// Makes an entry of the `tcspecial` section, its key and value as [`Tree`]
    /// does, and shows it to the observer.
    fn setting(&mut self, parts: SettingParts) -> Made<(String, Parameter)> {
        let at = parts.at;
        let v = Tree.setting(parts)?;
        self.0.setting(&v, at)?;
        Ok(v)
    }

    /// Makes a device group as [`Tree`] does, and shows it to the observer.
    fn group(&mut self, parts: GroupParts) -> Made<Group> {
        let at = parts.at;
        let v = Tree.group(parts)?;
        self.0.group(&v, at)?;
        Ok(v)
    }

    /// Makes a node as [`Tree`] does, and shows it to the observer.
    fn node(&mut self, parts: NodeParts) -> Made<NodeFile> {
        let at = parts.at;
        let v = Tree.node(parts)?;
        self.0.node(&v, at)?;
        Ok(v)
    }

    /// Makes a type's group of nodes as [`Tree`] does, and shows it to the
    /// observer.
    fn typed(&mut self, parts: TypedParts<Self>) -> Made<Typed> {
        let at = parts.at;
        let v = Tree.typed(parts.retyped())?;
        self.0.typed(&v, at)?;
        Ok(v)
    }

    /// Makes a command binding as [`Tree`] does, and shows it to the observer.
    fn command(&mut self, parts: CommandParts) -> Made<CommandBinding> {
        let at = parts.at;
        let v = Tree.command(parts)?;
        self.0.command(&v, at)?;
        Ok(v)
    }

    /// Makes a node's place in the editor as [`Tree`] does, and shows it to the
    /// observer.
    fn placed(&mut self, parts: PlacedParts) -> Made<Placed> {
        let at = parts.at;
        let v = Tree.placed(parts)?;
        self.0.placed(&v, at)?;
        Ok(v)
    }

    /// Makes a concern the editor sets aside as [`Tree`] does, and shows it to
    /// the observer.
    fn aside(&mut self, parts: AsideParts) -> Made<Aside> {
        let at = parts.at;
        let v = Tree.aside(parts)?;
        self.0.aside(&v, at)?;
        Ok(v)
    }

    /// Makes the editor's section as [`Tree`] does, and shows it to the
    /// observer.
    fn editor(&mut self, parts: EditorParts<Self>) -> Made<TcsCfge> {
        let at = parts.at;
        let v = Tree.editor(parts.retyped())?;
        self.0.editor(&v, at)?;
        Ok(v)
    }

    /// Makes the whole file as [`Tree`] does, and shows it to the observer.
    fn file(&mut self, parts: FileParts<Self>) -> Made<GraphFile> {
        let at = parts.at;
        let v = Tree.file(parts.retyped())?;
        self.0.file(&v, at)?;
        Ok(v)
    }
}

/// Why the reader stopped, and where.
pub(crate) struct Fail {
    /// The byte offset in the text it is reported at.
    pub(crate) offset: u64,
    /// The message.
    pub(crate) why: String,
}

/// What a step of the reader gives.
pub(crate) type Step<T> = Result<T, Fail>;

/// An element's start: its name, its attributes and where it is.
pub(crate) struct Element {
    /// The element's name, as written.
    pub(crate) name: String,
    /// Its attributes, each name and value, the value unescaped.
    pub(crate) attributes: Vec<(String, String)>,
    /// The byte offset of its `<`.
    pub(crate) offset: u64,
}

impl Element {
    /// Says what to tell an element about an attribute it may not have.
    ///
    /// # Arguments
    ///
    /// * `allowed` - The attributes it may have, none for an element that
    ///               may have none.
    ///
    /// # Returns
    ///
    /// Nothing, where every attribute it has is allowed.
    ///
    /// # Errors
    ///
    /// A message for the first attribute not allowed.
    pub(crate) fn only(&self, allowed: &[&str]) -> Step<()> {
        let Some((odd, _)) = self
            .attributes
            .iter()
            .find(|(name, _)| !allowed.contains(&name.as_str()))
        else {
            return Ok(());
        };
        let may = match allowed {
            [] => "no attributes".to_string(),
            [one] => format!("the attribute {one} and no other"),
            many => format!("the attributes {} and no other", many.join(", ")),
        };
        Err(self.fail(format!(
            "<{}> has {may}, and this one has the attribute {odd}",
            self.name
        )))
    }

    /// Finds an attribute's value.
    ///
    /// # Arguments
    ///
    /// * `name` - The attribute.
    ///
    /// # Returns
    ///
    /// Its value, if the element has it.
    pub(crate) fn attribute(&self, name: &str) -> Option<String> {
        self.attributes
            .iter()
            .find(|(at, _)| at == name)
            .map(|(_, value)| value.clone())
    }

    /// Makes a failure reported at this element.
    ///
    /// # Arguments
    ///
    /// * `why` - The message.
    ///
    /// # Returns
    ///
    /// The failure.
    pub(crate) fn fail(&self, why: impl Into<String>) -> Fail {
        Fail {
            offset: self.offset,
            why: why.into(),
        }
    }
}

/// What an element holds, where it may hold text or elements.
pub(crate) enum Content {
    /// Text, trimmed; empty for an element with nothing in it.
    Text(String),
    /// Elements, each with its text.
    Elements(Vec<(Element, String)>),
}

/// What makes one text of a mapping's names and texts, or says why not:
/// see [`Reader::content_mapping`].
pub(crate) type Mapping = fn(&[(String, String)]) -> Result<String, String>;

/// The reader: the parser's events, and the text they come from.
pub(crate) struct Reader<'t> {
    /// The text, for positions.
    text: &'t str,
    /// The parser.
    xml: quick_xml::Reader<&'t [u8]>,
}

impl<'t> Reader<'t> {
    /// Starts reading a text.
    ///
    /// An empty element comes as a start and an end, so that every element
    /// is read one way.
    ///
    /// # Arguments
    ///
    /// * `text` - The text.
    ///
    /// # Returns
    ///
    /// The reader, at the start.
    pub(crate) fn new(text: &'t str) -> Self {
        let mut xml = quick_xml::Reader::from_str(text);
        xml.config_mut().expand_empty_elements = true;
        Reader { text, xml }
    }

    /// Says where an offset is, as a part gives it.
    ///
    /// # Arguments
    ///
    /// * `offset` - The byte offset.
    ///
    /// # Returns
    ///
    /// Its line and column.
    pub(crate) fn at(&self, offset: u64) -> Position {
        let (line, column) = line_and_column(self.text, offset);
        Position { line, column }
    }

    /// Reads the next event that says something, passing over comments,
    /// processing instructions and the declarations before the root.
    ///
    /// # Returns
    ///
    /// Where the event starts, and the event.
    ///
    /// # Errors
    ///
    /// The parser's, for text that is not XML, where it went wrong.
    pub(crate) fn event(&mut self) -> Step<(u64, Event<'t>)> {
        loop {
            let offset = self.xml.buffer_position();
            match self.xml.read_event() {
                Err(e) => {
                    return Err(Fail {
                        offset: self.xml.error_position(),
                        why: e.to_string(),
                    })
                }
                Ok(Event::Comment(_) | Event::PI(_) | Event::Decl(_))
                | Ok(Event::DocType(_)) => continue,
                Ok(event) => return Ok((offset, event)),
            }
        }
    }

    /// Reads an element's start.
    ///
    /// # Arguments
    ///
    /// * `offset` - Where it starts.
    /// * `start`  - The start tag.
    ///
    /// # Returns
    ///
    /// The element's name and attributes.
    ///
    /// # Errors
    ///
    /// An attribute that does not parse.
    pub(crate) fn element(offset: u64, start: &BytesStart) -> Step<Element> {
        let name = start.name().as_ref().to_string();
        let mut attributes = Vec::new();
        for attribute in start.attributes() {
            let fail = |e: &dyn std::fmt::Display| Fail {
                offset,
                why: e.to_string(),
            };
            let attribute = attribute.map_err(|e| fail(&e))?;
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|e| fail(&e))?;
            let key = attribute.key.as_ref().to_string();
            // A value is read as written: see `untrimmed`.
            untrimmed(&format!("<{name} {key}=...>"), &value)
                .map_err(|e| fail(&e))?;
            attributes.push((key, value.into_owned()));
        }
        Ok(Element {
            name,
            attributes,
            offset,
        })
    }

    /// Reads what an element holds, as text or as elements with text.
    ///
    /// # Arguments
    ///
    /// * `parent` - The element.
    ///
    /// # Returns
    ///
    /// Its text, or its elements.
    ///
    /// # Errors
    ///
    /// Text beside elements, an element inside one of its elements, and
    /// what the parser refuses.
    pub(crate) fn content(&mut self, parent: &Element) -> Step<Content> {
        self.content_mapping(parent, None)
    }

    /// Reads what an element holds, as [`Reader::content`] does, but for
    /// one of its elements that may hold elements of its own, a mapping,
    /// which is made one text.
    ///
    /// # Arguments
    ///
    /// * `parent` - The element.
    /// * `mapped` - The name of the element that may be a mapping, and what
    ///              makes its text of each of its elements' names and texts;
    ///              `None` for none.
    ///
    /// # Returns
    ///
    /// Its text, or its elements.
    ///
    /// # Errors
    ///
    /// As [`Reader::content`], and what `mapped` refuses.
    pub(crate) fn content_mapping(
        &mut self,
        parent: &Element,
        mapped: Option<(&str, Mapping)>,
    ) -> Step<Content> {
        let mut text = String::new();
        let mut elements = Vec::new();
        loop {
            let (offset, event) = self.event()?;
            match event {
                Event::Start(start) => {
                    let child = Self::element(offset, &start)?;
                    let said = match mapped {
                        Some((name, join)) if child.name == name => {
                            match self.content(&child)? {
                                Content::Text(text) => text,
                                Content::Elements(inner) => {
                                    let pairs: Vec<(String, String)> = inner
                                        .into_iter()
                                        .map(|(e, text)| (e.name, text))
                                        .collect();
                                    join(&pairs)
                                        .map_err(|why| child.fail(why))?
                                }
                            }
                        }
                        _ => self.text_of(&child)?,
                    };
                    elements.push((child, said));
                }
                Event::End(_) => break,
                Event::Text(t) => text.push_str(&t.xml10_content()),
                Event::CData(t) => text.push_str(&t.xml10_content()),
                Event::GeneralRef(r) => text.push(Self::entity(offset, &r)?),
                Event::Eof => {
                    return Err(parent.fail(format!(
                        "the file ends inside <{}>",
                        parent.name
                    )))
                }
                _ => {}
            }
        }
        // Space between elements, or all there is in an empty one, is
        // layout; text is a value, read as written: see `untrimmed`.
        let text = match text.trim() {
            "" => "",
            _ => text.as_str(),
        };
        match (elements.is_empty(), text.is_empty()) {
            (true, _) => {
                untrimmed(&format!("<{}>", parent.name), text)
                    .map_err(|why| parent.fail(why))?;
                Ok(Content::Text(text.to_string()))
            }
            (false, true) => Ok(Content::Elements(elements)),
            (false, false) => Err(parent.fail(format!(
                "<{}> holds elements and the text \"{text}\" beside them: \
                 it holds one or the other",
                parent.name
            ))),
        }
    }

    /// Reads the value an element holds, refusing an element inside it,
    /// and a space, tab or line break around the value: see `untrimmed`.
    ///
    /// # Arguments
    ///
    /// * `element` - The element.
    ///
    /// # Returns
    ///
    /// Its text, as written; empty for an element with nothing in it, or
    /// nothing but space.
    ///
    /// # Errors
    ///
    /// An element inside it, a space around the value, and what the parser
    /// refuses.
    pub(crate) fn text_of(&mut self, element: &Element) -> Step<String> {
        let text = self.raw_text_of(element)?;
        if text.trim().is_empty() {
            return Ok(String::new());
        }
        untrimmed(&format!("<{}>", element.name), &text)
            .map_err(|why| element.fail(why))?;
        Ok(text)
    }

    /// Reads the prose an element holds, a description, refusing an element
    /// inside it. Prose is trimmed, not refused with a space around it: it
    /// is laid out over lines, and the words are what matter.
    ///
    /// # Arguments
    ///
    /// * `element` - The element.
    ///
    /// # Returns
    ///
    /// Its text, trimmed.
    ///
    /// # Errors
    ///
    /// An element inside it, and what the parser refuses.
    pub(crate) fn prose_of(&mut self, element: &Element) -> Step<String> {
        Ok(self.raw_text_of(element)?.trim().to_string())
    }

    /// Reads the text an element holds, as written, refusing an element
    /// inside it.
    ///
    /// # Arguments
    ///
    /// * `element` - The element.
    ///
    /// # Returns
    ///
    /// Its text, untrimmed.
    ///
    /// # Errors
    ///
    /// An element inside it, and what the parser refuses.
    fn raw_text_of(&mut self, element: &Element) -> Step<String> {
        let mut text = String::new();
        loop {
            let (offset, event) = self.event()?;
            match event {
                Event::Start(start) => {
                    return Err(Fail {
                        offset,
                        why: format!(
                            "<{}> holds a value, and not the element <{}>",
                            element.name,
                            start.name().as_ref()
                        ),
                    })
                }
                Event::End(_) => return Ok(text),
                Event::Text(t) => text.push_str(&t.xml10_content()),
                Event::CData(t) => text.push_str(&t.xml10_content()),
                Event::GeneralRef(r) => text.push(Self::entity(offset, &r)?),
                Event::Eof => {
                    return Err(element.fail(format!(
                        "the file ends inside <{}>",
                        element.name
                    )))
                }
                _ => {}
            }
        }
    }

    /// Reads a reference in text: a character, or one of the five entities
    /// XML defines.
    ///
    /// # Arguments
    ///
    /// * `offset`    - Where it is.
    /// * `reference` - The reference.
    ///
    /// # Returns
    ///
    /// The character it stands for.
    ///
    /// # Errors
    ///
    /// A reference to anything else.
    fn entity(
        offset: u64,
        reference: &quick_xml::events::BytesRef,
    ) -> Step<char> {
        let fail = |why: String| Fail { offset, why };
        if let Some(c) = reference
            .resolve_char_ref()
            .map_err(|e| fail(e.to_string()))?
        {
            return Ok(c);
        }
        let name: &str = reference;
        resolve_predefined_entity(name)
            .and_then(|s| s.chars().next())
            .ok_or_else(|| {
                fail(format!(
                    "&{name}; is not one of the entities XML defines: write \
                     the character itself"
                ))
            })
    }

    /// Reads the elements an element holds, calling a function for each.
    ///
    /// # Arguments
    ///
    /// * `parent` - The element.
    /// * `each`   - Called with each element it holds, at its start; it
    ///              reads the element to its end.
    ///
    /// # Returns
    ///
    /// Nothing, once the element's end is read.
    ///
    /// # Errors
    ///
    /// Text in the element, and whatever `each` refuses.
    pub(crate) fn children(
        &mut self,
        parent: &Element,
        mut each: impl FnMut(&mut Self, Element) -> Step<()>,
    ) -> Step<()> {
        loop {
            let (offset, event) = self.event()?;
            let text = match event {
                Event::Start(start) => {
                    let child = Self::element(offset, &start)?;
                    each(self, child)?;
                    continue;
                }
                Event::End(_) => return Ok(()),
                Event::Text(t) => t.xml10_content().into_owned(),
                Event::CData(t) => t.xml10_content().into_owned(),
                Event::GeneralRef(r) => r.to_string(),
                Event::Eof => {
                    return Err(parent.fail(format!(
                        "the file ends inside <{}>",
                        parent.name
                    )))
                }
                _ => continue,
            };
            if !text.trim().is_empty() {
                return Err(Fail {
                    offset,
                    why: format!(
                        "<{}> holds elements, and not the text \"{}\"",
                        parent.name,
                        text.trim()
                    ),
                });
            }
        }
    }

    /// Reads a file's root element's start: the one element a file is.
    ///
    /// # Arguments
    ///
    /// * `word` - The element it must be: `configuration`.
    /// * `what` - What a file is, for the messages: "a configuration".
    ///
    /// # Returns
    ///
    /// The element, at its start.
    ///
    /// # Errors
    ///
    /// No element, something else first, or another element.
    pub(crate) fn root(&mut self, word: &str, what: &str) -> Step<Element> {
        let root = loop {
            let (offset, event) = self.event()?;
            match event {
                Event::Start(start) => break Self::element(offset, &start)?,
                Event::Text(t) if t.xml10_content().trim().is_empty() => {}
                Event::Eof => {
                    return Err(Fail {
                        offset,
                        why: format!("the file has no <{word}> element"),
                    })
                }
                _ => {
                    return Err(Fail {
                        offset,
                        why: format!(
                            "{what} is one <{word}> element, and this is \
                             something else"
                        ),
                    })
                }
            }
        };
        if root.name != word {
            return Err(root.fail(format!(
                "{what} is a <{word}> element, and this one is <{}>",
                root.name
            )));
        }
        Ok(root)
    }

    /// Reads what follows a file's root element, which is nothing.
    ///
    /// # Arguments
    ///
    /// * `word` - The root element: `configuration`.
    /// * `what` - What a file is, for the message: "a configuration".
    ///
    /// # Returns
    ///
    /// Nothing, at the end of the text.
    ///
    /// # Errors
    ///
    /// Anything but white space and comments.
    pub(crate) fn end(&mut self, word: &str, what: &str) -> Step<()> {
        loop {
            let (offset, event) = self.event()?;
            match event {
                Event::Eof => return Ok(()),
                Event::Text(t) if t.xml10_content().trim().is_empty() => {}
                _ => {
                    return Err(Fail {
                        offset,
                        why: format!(
                            "nothing follows </{word}>: {what} is the one \
                             element"
                        ),
                    })
                }
            }
        }
    }

    /// Reads a whole file.
    ///
    /// # Arguments
    ///
    /// * `h` - The handler.
    ///
    /// # Returns
    ///
    /// What it made of the file.
    ///
    /// # Errors
    ///
    /// Whatever the reader or the handler refuses.
    fn file<H: Handler>(&mut self, h: &mut H) -> Step<H::File> {
        let root = self.root("configuration", "a configuration")?;
        root.only(&[
            "xmlns:xsi",
            "xsi:noNamespaceSchemaLocation",
            "noNamespaceSchemaLocation",
        ])?;
        let mut parts: FileParts<H> = FileParts {
            xml_schema_namespace: root.attribute("xmlns:xsi"),
            xml_schema_location: root
                .attribute("xsi:noNamespaceSchemaLocation")
                .or_else(|| root.attribute("noNamespaceSchemaLocation")),
            description: None,
            include: Vec::new(),
            exports: None,
            tcspecial: None,
            device_groups: Vec::new(),
            gateways: Vec::new(),
            vehicle: Vec::new(),
            devices: Vec::new(),
            commands: Vec::new(),
            editor: None,
            at: self.at(root.offset),
        };
        let mut seen = BTreeSet::new();
        self.children(&root, |r, section| {
            let name = section.name.as_str();
            if !super::SECTIONS.contains(&name) {
                return Err(section.fail(unknown_section(name)));
            }
            // A list is an element repeated, so these may be; the others
            // are said once.
            let repeats =
                matches!(name, "include" | "device_groups" | "commands");
            if !seen.insert(name.to_string()) && !repeats {
                return Err(section.fail(section_twice(name)));
            }
            match name {
                "description" => {
                    section.only(&[])?;
                    parts.description = Some(r.prose_of(&section)?);
                }
                "include" => parts.include.push(r.include(h, &section)?),
                "exports" => parts.exports = Some(r.exports(h, &section)?),
                "tcspecial" => {
                    parts.tcspecial = Some(r.tcspecial(h, &section)?)
                }
                "device_groups" => {
                    let (name, polling_interval) = r.pair(
                        &section,
                        "a device group",
                        "name",
                        "polling_interval",
                    )?;
                    let at = r.at(section.offset);
                    parts.device_groups.push(
                        h.group(GroupParts {
                            name,
                            polling_interval,
                            at,
                        })
                        .map_err(|why| section.fail(why))?,
                    );
                }
                "gateways" => {
                    parts.gateways = r.section(h, &section, Section::Gateway)?
                }
                "vehicle" => {
                    parts.vehicle = r.section(h, &section, Section::Vehicle)?
                }
                "devices" => {
                    parts.devices = r.section(h, &section, Section::Devices)?
                }
                "commands" => {
                    let (from, sets) =
                        r.pair(&section, "a command", "from", "sets")?;
                    let at = r.at(section.offset);
                    parts.commands.push(
                        h.command(CommandParts { from, sets, at })
                            .map_err(|why| section.fail(why))?,
                    );
                }
                _ => parts.editor = Some(r.editor(h, &section)?),
            }
            Ok(())
        })?;
        self.end("configuration", "a configuration")?;
        h.file(parts).map_err(|why| root.fail(why))
    }

    /// Reads an `<include>`.
    ///
    /// # Arguments
    ///
    /// * `h`       - The handler.
    /// * `element` - The element, at its start.
    ///
    /// # Returns
    ///
    /// What the handler made of it.
    ///
    /// # Errors
    ///
    /// An include without both attributes, one with anything inside it, and
    /// the handler's refusal.
    fn include<H: Handler>(
        &mut self,
        h: &mut H,
        element: &Element,
    ) -> Step<H::Include> {
        element.only(&["name", "path"])?;
        match self.content(element)? {
            Content::Text(text) if text.is_empty() => {}
            Content::Text(text) if element.attributes.is_empty() => {
                return Err(element.fail(bare_include(&text)))
            }
            _ => {
                return Err(element.fail(
                    "an include is written <include name=\"...\" \
                     path=\"...\"/>, with nothing inside it",
                ))
            }
        }
        let (name, path) =
            include_of(element.attribute("name"), element.attribute("path"))
                .map_err(|why| element.fail(why))?;
        let at = self.at(element.offset);
        h.include(IncludeParts { name, path, at })
            .map_err(|why| element.fail(why))
    }

    /// Reads `<exports>`.
    ///
    /// # Arguments
    ///
    /// * `h`       - The handler.
    /// * `element` - The element, at its start.
    ///
    /// # Returns
    ///
    /// What the handler made of it.
    ///
    /// # Errors
    ///
    /// An element that is not a terminal's, and the handler's refusal.
    fn exports<H: Handler>(
        &mut self,
        h: &mut H,
        element: &Element,
    ) -> Step<H::Exports> {
        element.only(&[])?;
        let mut parts = ExportsParts {
            world_in: Vec::new(),
            world_out: Vec::new(),
            moc_in: Vec::new(),
            moc_out: Vec::new(),
            at: self.at(element.offset),
        };
        self.children(element, |r, child| {
            child.only(&[])?;
            let list = match child.name.as_str() {
                "world-in" => &mut parts.world_in,
                "world-out" => &mut parts.world_out,
                "moc-in" => &mut parts.moc_in,
                "moc-out" => &mut parts.moc_out,
                other => return Err(child.fail(not_a_terminal(other))),
            };
            list.push(r.text_of(&child)?);
            Ok(())
        })?;
        h.exports(parts).map_err(|why| element.fail(why))
    }

    /// Reads `<tcspecial>`.
    ///
    /// # Arguments
    ///
    /// * `h`       - The handler.
    /// * `element` - The element, at its start.
    ///
    /// # Returns
    ///
    /// What the handler made of each element in it.
    ///
    /// # Errors
    ///
    /// An element said twice, one holding anything deeper than elements of
    /// text, and the handler's refusal.
    fn tcspecial<H: Handler>(
        &mut self,
        h: &mut H,
        element: &Element,
    ) -> Step<Vec<H::Setting>> {
        element.only(&[])?;
        let mut all = Vec::new();
        let mut seen = BTreeSet::new();
        self.children(element, |r, child| {
            child.only(&[])?;
            if !seen.insert(child.name.clone()) {
                return Err(child.fail(format!(
                    "<tcspecial> states <{}> twice",
                    child.name
                )));
            }
            let value = match r.content(&child)? {
                Content::Text(text) => Setting::Text(Scalar::of(text)),
                Content::Elements(elements) => {
                    let mut values = Vec::new();
                    let mut names = BTreeSet::new();
                    for (inner, text) in elements {
                        inner.only(&[])?;
                        if !names.insert(inner.name.clone()) {
                            return Err(inner.fail(format!(
                                "<{}> states <{}> twice",
                                child.name, inner.name
                            )));
                        }
                        values.push((inner.name, Scalar::of(text)));
                    }
                    Setting::Elements(values)
                }
            };
            let at = r.at(child.offset);
            all.push(
                h.setting(SettingParts {
                    element: child.name.clone(),
                    value,
                    at,
                })
                .map_err(|why| child.fail(why))?,
            );
            Ok(())
        })?;
        Ok(all)
    }

    /// Reads an element of exactly two elements of text: a
    /// `<device_groups>`'s `<name>` and `<polling_interval>`, a `<commands>`'s
    /// `<from>` and `<sets>`.
    ///
    /// # Arguments
    ///
    /// * `element` - The element, at its start.
    /// * `what`    - What it is, for the messages.
    /// * `first`   - The first element's name.
    /// * `second`  - The second's.
    ///
    /// # Returns
    ///
    /// The two texts.
    ///
    /// # Errors
    ///
    /// Either missing, either twice, and any other element.
    fn pair(
        &mut self,
        element: &Element,
        what: &str,
        first: &str,
        second: &str,
    ) -> Step<(String, String)> {
        element.only(&[])?;
        let spelled = format!(
            "<{0}><{first}>...</{first}><{second}>...</{second}></{0}>",
            element.name
        );
        let mut said: [Option<String>; 2] = [None, None];
        self.children(element, |r, child| {
            child.only(&[])?;
            let at = if child.name == first {
                0
            } else if child.name == second {
                1
            } else {
                return Err(child.fail(format!(
                    "{what} is written {spelled}, and this one holds <{}>",
                    child.name
                )));
            };
            if said[at].is_some() {
                return Err(
                    child.fail(format!("{what} states <{}> twice", child.name))
                );
            }
            said[at] = Some(r.text_of(&child)?);
            Ok(())
        })?;
        match said {
            [Some(a), Some(b)] => Ok((a, b)),
            [a, _] => Err(element.fail(format!(
                "{what} says no <{}>: write it as {spelled}",
                if a.is_none() { first } else { second }
            ))),
        }
    }

    /// Reads a section of nodes: `<gateways>`, `<vehicle>` or `<devices>`.
    ///
    /// # Arguments
    ///
    /// * `h`       - The handler.
    /// * `element` - The element, at its start.
    /// * `section` - Which section.
    ///
    /// # Returns
    ///
    /// What the handler made of each `<type>` in it.
    ///
    /// # Errors
    ///
    /// Anything but `<type>` elements, a type twice, and whatever a type
    /// refuses.
    fn section<H: Handler>(
        &mut self,
        h: &mut H,
        element: &Element,
        section: Section,
    ) -> Step<Vec<H::Typed>> {
        element.only(&[])?;
        let mut all = Vec::new();
        let mut types = BTreeSet::new();
        self.children(element, |r, child| {
            if child.name != "type" {
                return Err(child.fail(format!(
                    "<{}> holds <type name=\"...\"> elements and nothing \
                     else, and this one holds <{}>",
                    section.name(),
                    child.name
                )));
            }
            all.push(r.typed(h, &child, section, &mut types)?);
            Ok(())
        })?;
        Ok(all)
    }

    /// Reads a `<type>` of a node section.
    ///
    /// # Arguments
    ///
    /// * `h`       - The handler.
    /// * `element` - The element, at its start.
    /// * `section` - The section it is in.
    /// * `types`   - The types the section has said so far.
    ///
    /// # Returns
    ///
    /// What the handler made of it.
    ///
    /// # Errors
    ///
    /// A type with no name, one not of the section's, one said before, one
    /// with no nodes, anything in it but nodes, and the handler's refusal.
    fn typed<H: Handler>(
        &mut self,
        h: &mut H,
        element: &Element,
        section: Section,
        types: &mut BTreeSet<String>,
    ) -> Step<H::Typed> {
        let word = section.node_word();
        if let Some((odd, _)) =
            element.attributes.iter().find(|(name, _)| name != "name")
        {
            return Err(element.fail(format!(
                "a <type> in <{}> holds <{word} name=\"...\"> elements and \
                 has a name attribute, and nothing else: this one has the \
                 attribute {odd}",
                section.name()
            )));
        }
        // As written, and not trimmed as a value is: a type is one word, and
        // a space beside it is refused as it is in YAML.
        let Some(name) = element.attribute("name") else {
            return Err(element.fail(format!(
                "a <type> in <{}> has no name: write it as <type \
                 name=\"...\">",
                section.name()
            )));
        };
        type_of_section(section, &name).map_err(|why| element.fail(why))?;
        if !types.insert(name.clone()) {
            return Err(element.fail(type_twice(&name, section.name())));
        }
        let mut nodes = Vec::new();
        if let Some(kind) = hardware_kind(&name) {
            // A hardware type's nodes are under its makers, each maker's
            // under its parts: the layers are read here and the nodes come
            // out of them in one list, each knowing its part.
            let mut makers = BTreeSet::new();
            self.children(element, |r, child| {
                r.maker(
                    h,
                    &child,
                    section,
                    &name,
                    kind,
                    &mut makers,
                    &mut nodes,
                )
            })?;
        } else {
            self.children(element, |r, child| {
                if child.name != word {
                    return Err(child.fail(format!(
                        "a <type> in <{}> holds <{word} name=\"...\"> \
                         elements and has a name attribute, and nothing \
                         else: this one has <{}>",
                        section.name(),
                        child.name
                    )));
                }
                nodes.push(r.node(h, &child, section, &name, None, None)?);
                Ok(())
            })?;
        }
        if nodes.is_empty() {
            return Err(element.fail(format!(
                "type {name} in <{}> has no nodes in it: write its nodes, or \
                 leave the type out",
                section.name()
            )));
        }
        let at = self.at(element.offset);
        h.typed(TypedParts {
            section,
            name,
            nodes,
            at,
        })
        .map_err(|why| element.fail(why))
    }

    /// Reads one maker of a hardware type, `<manufacturer name="ti">`, and
    /// the nodes of its parts.
    ///
    /// # Arguments
    ///
    /// * `h`         - The handler.
    /// * `element`   - The element, at its start.
    /// * `section`   - The section it is in.
    /// * `node_type` - The type it is under.
    /// * `kind`      - That type's kind.
    /// * `makers`    - The type's makers so far, to refuse one said twice.
    /// * `nodes`     - The type's nodes so far, which this maker's join.
    ///
    /// # Returns
    ///
    /// `Ok(())` once its nodes are read.
    ///
    /// # Errors
    ///
    /// Anything but a maker, a maker with no name, one said twice, one with
    /// no parts, a refused part, and a node's refusal.
    #[allow(clippy::too_many_arguments)]
    fn maker<H: Handler>(
        &mut self,
        h: &mut H,
        element: &Element,
        section: Section,
        node_type: &str,
        kind: crate::types::DHType,
        makers: &mut BTreeSet<String>,
        nodes: &mut Vec<H::Node>,
    ) -> Step<()> {
        let word = section.node_word();
        if element.name != "manufacturer" {
            let why = if element.name == word {
                format!(
                    "{} {node_type} node is hardware, and is written inside \
                     its maker and part: <manufacturer name=\"ti\">, then \
                     <part name=\"ina226\">, then the node. Where they are \
                     not known, write <manufacturer name=\"{}\"> and a part \
                     number of its own, <part name=\"{}1\">",
                    article(node_type),
                    chip::UNKNOWN,
                    chip::UNK_PREFIX
                )
            } else {
                format!(
                    "a <type name=\"{node_type}\"> holds <manufacturer \
                     name=\"...\"> elements, each a maker of its parts, \
                     and this one has <{}>",
                    element.name
                )
            };
            return Err(element.fail(why));
        }
        let maker = self.layer_name(element, "manufacturer")?;
        if let Some(why) = chip::maker_refused(&maker) {
            return Err(element.fail(why));
        }
        if !makers.insert(maker.clone()) {
            return Err(element.fail(format!(
                "manufacturer {maker} is written twice in type {node_type}: \
                 put its parts in one"
            )));
        }
        let before = nodes.len();
        let mut parts = BTreeSet::new();
        self.children(element, |r, child| {
            if child.name != "part" {
                return Err(child.fail(format!(
                    "a <manufacturer> holds <part name=\"...\"> elements, \
                     each a part with its nodes in it, and this one has <{}>",
                    child.name
                )));
            }
            let number = r.layer_name(&child, "part")?;
            if let Some(why) = chip::part_refused(kind, &maker, &number) {
                return Err(child.fail(why));
            }
            let datasheet =
                child.attribute("datasheet").map(|a| a.trim().to_string());
            if let Some(address) = &datasheet {
                if let Some(why) =
                    chip::datasheet_refused(&maker, &number, address)
                {
                    return Err(child.fail(why));
                }
            }
            if !parts.insert(number.clone()) {
                return Err(child.fail(format!(
                    "part {number} is written twice in manufacturer \
                     {maker}: put its nodes in one"
                )));
            }
            let part = PartOf {
                manufacturer: maker.clone(),
                part: number.clone(),
            };
            let had = nodes.len();
            r.children(&child, |r, node| {
                if node.name != word {
                    return Err(node.fail(format!(
                        "a <part> holds <{word} name=\"...\"> elements, the \
                         nodes of that part, and this one has <{}>",
                        node.name
                    )));
                }
                nodes.push(r.node(
                    h,
                    &node,
                    section,
                    node_type,
                    Some(&part),
                    datasheet.as_deref(),
                )?);
                Ok(())
            })?;
            if nodes.len() == had {
                return Err(child.fail(format!(
                    "part {number} in manufacturer {maker} has no nodes in \
                     it: write its nodes, or leave it out"
                )));
            }
            Ok(())
        })?;
        if nodes.len() == before {
            return Err(element.fail(format!(
                "manufacturer {maker} in type {node_type} has no parts in \
                 it: write its parts, or leave it out"
            )));
        }
        Ok(())
    }

    /// The name a maker's or a part's element gives, its one attribute
    /// but for a part's `datasheet`.
    ///
    /// # Arguments
    ///
    /// * `element` - The element.
    /// * `what`    - `manufacturer` or `part`.
    ///
    /// # Returns
    ///
    /// The name, as written.
    ///
    /// # Errors
    ///
    /// An element with another attribute, or with no name.
    fn layer_name(&self, element: &Element, what: &str) -> Step<String> {
        let allowed = |name: &str| {
            name == "name" || (what == "part" && name == "datasheet")
        };
        if let Some((odd, _)) =
            element.attributes.iter().find(|(name, _)| !allowed(name))
        {
            let only = if what == "part" {
                "a name attribute and a datasheet, and nothing else"
            } else {
                "a name attribute and nothing else"
            };
            return Err(element.fail(format!(
                "a <{what}> has {only}: this one has the attribute {odd}"
            )));
        }
        element.attribute("name").ok_or_else(|| {
            element.fail(format!(
                "a <{what}> has no name: write it as <{what} name=\"...\">"
            ))
        })
    }

    /// Reads a node.
    ///
    /// # Arguments
    ///
    /// * `h`         - The handler.
    /// * `element`   - The element, at its start.
    /// * `section`   - The section it is in.
    /// * `node_type` - Its type.
    /// * `part`      - Its maker and part, for a hardware node.
    /// * `datasheet` - The datasheet its part's element gives, if any.
    ///
    /// # Returns
    ///
    /// What the handler made of it.
    ///
    /// # Errors
    ///
    /// A node with no name or an empty one, one with another attribute,
    /// one saying a word twice that does not repeat, the words a node does
    /// not say, and the handler's refusal.
    fn node<H: Handler>(
        &mut self,
        h: &mut H,
        element: &Element,
        section: Section,
        node_type: &str,
        part: Option<&PartOf>,
        datasheet: Option<&str>,
    ) -> Step<H::Node> {
        let word = section.node_word();
        let spelled = format!("<{word} name=\"...\">");
        let name = element.attribute("name").map(|n| n.trim().to_string());
        let whom = who(name.as_deref(), node_type);
        for (attribute, _) in &element.attributes {
            match attribute.as_str() {
                "name" => {}
                "type" => return Err(element.fail(own_type(&whom))),
                _ => {
                    return Err(element.fail(format!(
                        "<{word}> has a name attribute and no other, and \
                         {whom} has the attribute {attribute}: write it as \
                         an element inside the node"
                    )))
                }
            }
        }
        if name.as_deref().is_some_and(str::is_empty) {
            return Err(element.fail(format!(
                "a {node_type} node has an empty name: every node is named, \
                 {spelled}"
            )));
        }
        let mut parts = NodeParts {
            section,
            part: part.cloned(),
            datasheet: datasheet.map(str::to_string),
            node_type: node_type.to_string(),
            name: name.clone().unwrap_or_default(),
            group: None,
            attributes: Vec::new(),
            listed: Vec::new(),
            world_out: Vec::new(),
            moc_out: Vec::new(),
            world_in: Vec::new(),
            moc_in: Vec::new(),
            at: self.at(element.offset),
        };
        let mut seen = BTreeSet::new();
        self.children(element, |r, child| {
            let key = child.name.as_str();
            // A maker or a part is a layer hardware is written inside,
            // never a word of a node: here it is either a node that is not
            // hardware, or one written a level too deep.
            if matches!(key, "manufacturer" | "part") {
                let why = if hardware_kind(node_type).is_some() {
                    format!(
                        "{whom} has <{key}> inside it: a maker and a part \
                         are what a hardware node is written inside, \
                         <manufacturer name=\"ti\"> and then <part \
                         name=\"ina226\">"
                    )
                } else {
                    format!(
                        "{whom} has <{key}> inside it, and a {node_type} \
                         node is not hardware: only hardware has a maker"
                    )
                };
                return Err(child.fail(why));
            }
            if let Some((attribute, _)) = child.attributes.first() {
                return Err(child.fail(format!(
                    "<{key}> in {whom} has the attribute {attribute}: a \
                     value in a node is the text of its element"
                )));
            }
            // A link with several destinations, a sink's names and a listed
            // attribute are written as one element for each, so those
            // repeat; nothing else does.
            let repeats =
                matches!(key, "world-out" | "moc-out" | "world-in" | "moc-in")
                    || LISTED.contains(&key)
                    || recorded(key).is_some();
            if !seen.insert(key.to_string()) && !repeats {
                return Err(child.fail(format!("{whom} states <{key}> twice")));
            }
            match key {
                "name" => {
                    return Err(child.fail(format!(
                        "a node is named as {spelled}, and not by <name>"
                    )))
                }
                "type" => return Err(child.fail(own_type(&whom))),
                "editor" => return Err(child.fail(POSITION_ON_NODE)),
                "inputs" => return Err(child.fail(inputs_said(&whom))),
                "group" => parts.group = Some(r.text_of(&child)?),
                "world-out" | "moc-out" => {
                    let to = match r.content(&child)? {
                        Content::Text(text) if !text.is_empty() => text,
                        Content::Text(_) => {
                            return Err(child.fail(NO_DESTINATION))
                        }
                        Content::Elements(inner) => {
                            return Err(
                                child.fail(destination_entry(&inner[0].0.name))
                            )
                        }
                    };
                    if key == "world-out" {
                        parts.world_out.push(to);
                    } else {
                        parts.moc_out.push(to);
                    }
                }
                "world-in" | "moc-in" => {
                    let said = r.text_of(&child)?;
                    let name =
                        sink_name(key, &said).map_err(|why| child.fail(why))?;
                    if key == "world-in" {
                        parts.world_in.push(name);
                    } else {
                        parts.moc_in.push(name);
                    }
                }
                recording if recorded(recording).is_some() => {
                    let record = recorded(recording).expect("a record list");
                    let fields = match r.content(&child)? {
                        Content::Elements(inner) => inner
                            .into_iter()
                            .map(|(field, text)| (field.name, text))
                            .collect::<Vec<_>>(),
                        Content::Text(_) => {
                            return Err(child.fail(format!(
                                "{whom}: each <{key}> holds its fields as \
                                 elements, such as <register>0x02</register>\
                                 <bytes>2</bytes>"
                            )))
                        }
                    };
                    let one = record_text(&whom, record, &fields)
                        .map_err(|why| child.fail(why))?;
                    match parts.listed.iter_mut().find(|(at, _)| at == key) {
                        Some((_, each)) => each.push(one),
                        None => parts.listed.push((key.to_string(), vec![one])),
                    }
                }
                listing if LISTED.contains(&listing) => {
                    let said = r.text_of(&child)?;
                    let one = listed_entry(&whom, key, &said)
                        .map_err(|why| child.fail(why))?;
                    match parts.listed.iter_mut().find(|(at, _)| at == key) {
                        Some((_, each)) => each.push(one),
                        None => parts.listed.push((key.to_string(), vec![one])),
                    }
                }
                // Everything else is an attribute of the node, which is
                // where a word nothing reads ends up -- and is refused by
                // name against what the type takes. See `reach::reach_of`.
                _ => {
                    let value = r.text_of(&child)?;
                    parts.attributes.push((key.to_string(), Scalar::of(value)));
                }
            }
            Ok(())
        })?;
        if name.is_none() {
            return Err(element.fail(format!(
                "a {node_type} node has no name: write it as {spelled}"
            )));
        }
        h.node(parts).map_err(|why| element.fail(why))
    }

    /// Reads `<tcs-cfge>`.
    ///
    /// # Arguments
    ///
    /// * `h`       - The handler.
    /// * `element` - The element, at its start.
    ///
    /// # Returns
    ///
    /// What the handler made of it.
    ///
    /// # Errors
    ///
    /// Anything but its two lists, either twice, whatever an entry of them
    /// refuses, and the handler's refusal.
    fn editor<H: Handler>(
        &mut self,
        h: &mut H,
        element: &Element,
    ) -> Step<H::Editor> {
        element.only(&[])?;
        let mut parts = EditorParts {
            nodes: Vec::new(),
            set_aside: Vec::new(),
            at: self.at(element.offset),
        };
        let mut seen = BTreeSet::new();
        self.children(element, |r, list| {
            list.only(&[])?;
            let names: &'static [&'static str] = match list.name.as_str() {
                "nodes" => &["x", "y"],
                "set-aside" => &["concern"],
                other => {
                    return Err(list.fail(format!(
                        "<tcs-cfge> holds <nodes> and <set-aside>, and not \
                         <{other}>"
                    )))
                }
            };
            if !seen.insert(list.name.clone()) {
                return Err(list
                    .fail(format!("<tcs-cfge> states <{}> twice", list.name)));
            }
            let what = if list.name == "nodes" {
                "nodes"
            } else {
                "set-aside"
            };
            let mut all: Vec<(String, BTreeMap<String, String>)> = Vec::new();
            r.children(&list, |r, entry| {
                if entry.name != "node" {
                    return Err(entry.fail(format!(
                        "<{what}> holds <node name=\"...\"> elements and \
                         nothing else, and this one has <{}>",
                        entry.name
                    )));
                }
                let (name, mut said) = r.entry(&entry, what, names)?;
                let again = all.iter().any(|(n, s)| {
                    n == &name && (what == "nodes" || s == &said)
                });
                if again {
                    return Err(entry.fail(entry_twice(what, &name)));
                }
                let at = r.at(entry.offset);
                if what == "nodes" {
                    let axis = |axis: &str| {
                        coordinate(
                            &name,
                            axis,
                            &said.get(axis).cloned().unwrap_or_default(),
                        )
                        .map_err(|why| entry.fail(why))
                    };
                    let x = axis("x")?;
                    let y = axis("y")?;
                    parts.nodes.push(
                        h.placed(PlacedParts {
                            name: name.clone(),
                            x,
                            y,
                            at,
                        })
                        .map_err(|why| entry.fail(why))?,
                    );
                } else {
                    let concern = said.remove("concern").unwrap_or_default();
                    parts.set_aside.push(
                        h.aside(AsideParts {
                            name: name.clone(),
                            concern: concern.clone(),
                            at,
                        })
                        .map_err(|why| entry.fail(why))?,
                    );
                    said.insert("concern".to_string(), concern);
                }
                all.push((name, said));
                Ok(())
            })
        })?;
        h.editor(parts).map_err(|why| element.fail(why))
    }

    /// Reads a `<node>` of the editor's lists, which says everything in its
    /// attributes.
    ///
    /// # Arguments
    ///
    /// * `element` - The element, at its start.
    /// * `what`    - The list, for the messages.
    /// * `names`   - The attributes it has beside `name`, all required.
    ///
    /// # Returns
    ///
    /// The node it names, and its other attributes by name, trimmed.
    ///
    /// # Errors
    ///
    /// An attribute it does not have, one it lacks, and anything inside it.
    fn entry(
        &mut self,
        element: &Element,
        what: &str,
        names: &[&str],
    ) -> Step<(String, BTreeMap<String, String>)> {
        let spelled = format!(
            "<node name=\"...\" {}/>",
            names
                .iter()
                .map(|n| format!("{n}=\"...\""))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let mut name = None;
        let mut said = BTreeMap::new();
        for (key, value) in &element.attributes {
            let value = value.trim().to_string();
            if key == "name" {
                name = Some(value);
            } else if names.contains(&key.as_str()) {
                said.insert(key.clone(), value);
            } else {
                return Err(element.fail(format!(
                    "an entry of {what} is written {spelled}, and this one \
                     says the attribute {key}"
                )));
            }
        }
        match self.content(element)? {
            Content::Text(text) if text.is_empty() => {}
            _ => {
                return Err(element.fail(format!(
                    "an entry of {what} is written {spelled}, with nothing \
                     inside it"
                )))
            }
        }
        let name = name.filter(|n| !n.is_empty()).ok_or_else(|| {
            element.fail(format!(
                "an entry of {what} names no node: write it as {spelled}"
            ))
        })?;
        if let Some(missing) = names.iter().find(|n| !said.contains_key(**n)) {
            return Err(element.fail(format!(
                "the entry of {what} for \"{name}\" says no {missing}: write \
                 it as {spelled}"
            )));
        }
        Ok((name, said))
    }
}
