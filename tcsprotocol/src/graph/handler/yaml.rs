//! Reading a `.ytcs` file through callbacks shaped to YAML.
//!
//! YAML says everything with three things -- a mapping, a sequence and a
//! scalar -- and a configuration's YAML spelling is those three put
//! together in one shape: a mapping of sections; a section a sequence of
//! entries, each a mapping of one key, `type i2c`, whose value is the
//! sequence of its nodes; a node a mapping whose first key is the word for
//! its section (`device: temp_1`) and whose others are its attributes, its
//! links and its sinks' names. [`parse`] reads that shape with serde, which
//! is YAML's own model of it, and calls a [`Handler`] for each thing it
//! holds, bottom-up; [`Tree`] is the handler that makes the
//! [`GraphFile`] every program reads.
//!
//! A refusal -- the reader's or a handler's -- is a serde error, which the
//! YAML parser gives the path of keys to and the line and column of: so a
//! callback's message need not say where it is.

use std::collections::BTreeSet;
use std::fmt;

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;

use super::super::grouped::{type_of_section, Typed};
use super::super::parameters::Parameter;
use super::super::{
    exports::Exports, record_text, recorded, types_in, Aside, CommandBinding,
    GraphFile, Group, Include, NodeFile, PartOf, Placed, Section, TcsCfge,
    LISTED,
};
use super::{
    article, bare_include, coordinate, destination_entry, entry_twice,
    hardware_kind, include_of, inputs_said, listed_entry, node_file,
    not_a_terminal, own_type, section_twice, sink_name, tcspecial_of,
    type_twice, unknown_section, untrimmed, who, NodeSaid, NO_DESTINATION,
    POSITION_ON_NODE,
};
use crate::endpoint_config::Scalar;
use crate::node::chip;
use crate::types::DHType;
use crate::{TcsError, TcsResult};

/// What a callback returns: what the handler made of a thing, or why it
/// refuses the file, in words the reader puts the place beside.
pub type Made<T> = Result<T, String>;

/// One callback for each thing a YAML configuration file holds.
///
/// Each associated type is what the handler makes of such a thing, and the
/// callback makes it from the thing's parts: its scalars, and what the
/// handler made of each thing inside it, which were handed to their own
/// callbacks first. A type a handler has no use for can be `()`. A callback
/// that returns an error stops the reading, and [`parse`] returns it, at the
/// place in the file the reader had got to.
pub trait Handler {
    /// What an entry of the `include` list is made into.
    type Include;
    /// What the `exports` section is made into.
    type Exports;
    /// What one entry of the `tcspecial` section is made into.
    type Setting;
    /// What an entry of `device_groups` is made into.
    type Group;
    /// What a node is made into.
    type Node;
    /// What an entry of a node section -- a type and its nodes -- is made
    /// into.
    type Typed;
    /// What an entry of `commands` is made into.
    type Command;
    /// What an entry of the editor's `nodes` is made into.
    type Placed;
    /// What an entry of the editor's `set-aside` is made into.
    type Aside;
    /// What the editor's `tcs-cfge` section is made into.
    type Editor;
    /// What the whole file is made into.
    type File;

    /// Makes something of an entry of the `include` list.
    ///
    /// # Arguments
    ///
    /// * `parts` - The entry's two scalars.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn include(&mut self, parts: IncludeParts) -> Made<Self::Include>;

    /// Makes something of the `exports` section.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its four sequences.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn exports(&mut self, parts: ExportsParts) -> Made<Self::Exports>;

    /// Makes something of one entry of the `tcspecial` section.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its key and its scalar or mapping.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn setting(&mut self, parts: SettingParts) -> Made<Self::Setting>;

    /// Makes something of an entry of `device_groups`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its two scalars.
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
    /// * `parts` - Its mapping, read.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn node(&mut self, parts: NodeParts) -> Made<Self::Node>;

    /// Makes something of an entry of a node section: `type i2c:` and its
    /// nodes.
    ///
    /// # Arguments
    ///
    /// * `parts` - The entry's key and what was made of each node.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn typed(&mut self, parts: TypedParts<Self>) -> Made<Self::Typed>;

    /// Makes something of an entry of `commands`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its two scalars.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn command(&mut self, parts: CommandParts) -> Made<Self::Command>;

    /// Makes something of an entry of the editor's `nodes`.
    ///
    /// # Arguments
    ///
    /// * `parts` - The node it names and where it was drawn.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn placed(&mut self, parts: PlacedParts) -> Made<Self::Placed>;

    /// Makes something of an entry of the editor's `set-aside`.
    ///
    /// # Arguments
    ///
    /// * `parts` - The node it names and the concern.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn aside(&mut self, parts: AsideParts) -> Made<Self::Aside>;

    /// Makes something of the editor's `tcs-cfge` section.
    ///
    /// # Arguments
    ///
    /// * `parts` - What was made of each of its entries.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// Why the handler refuses the file.
    fn editor(&mut self, parts: EditorParts<Self>) -> Made<Self::Editor>;

    /// Makes something of the whole file.
    ///
    /// # Arguments
    ///
    /// * `parts` - What was made of each section.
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

/// An entry of the `include` list: `- { subdiagram: zone, path: ../zone }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncludeParts {
    /// The `subdiagram` scalar: the subdiagram's name.
    pub subdiagram: String,
    /// The `path` scalar: the file's path from this file's directory,
    /// without its extension.
    pub path: String,
}

/// The `exports` section: a sequence of node names under each terminal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportsParts {
    /// The `world-in` sequence.
    pub world_in: Vec<String>,
    /// The `world-out` sequence.
    pub world_out: Vec<String>,
    /// The `moc-in` sequence.
    pub moc_in: Vec<String>,
    /// The `moc-out` sequence.
    pub moc_out: Vec<String>,
}

/// What one key of the `tcspecial` section holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    /// A scalar: `gateway: radio`.
    Scalar(Scalar),
    /// A mapping of scalars, each key once: `beacon:` with `send:` and the
    /// rest under it.
    Mapping(Vec<(String, Scalar)>),
}

/// One entry of the `tcspecial` section.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingParts {
    /// The key.
    pub key: String,
    /// What it holds.
    pub value: Setting,
}

/// An entry of `device_groups`:
/// `- { name: zone_temps, polling_interval: 1 s }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupParts {
    /// The `name` scalar.
    pub name: String,
    /// The `polling_interval` scalar, as written.
    pub polling_interval: String,
}

/// A node: a mapping under its type's entry, `- device: temp_1` and the
/// rest of its keys.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeParts {
    /// The section it is written in.
    pub section: Section,
    /// The maker and part it is written under, for a hardware node: the
    /// layers between its type and it. `None` for any other node.
    pub part: Option<PartOf>,
    /// The datasheet its part's entry gives, `- datasheet: <address>` first
    /// in the part's list, where it gives one: see
    /// [`chip::datasheet_refused`].
    pub datasheet: Option<String>,
    /// Its type, from the key of the entry it is written under.
    pub node_type: String,
    /// The scalar under the key that names it -- the section's word,
    /// `device`, `compute` or `gateway` -- trimmed.
    pub name: String,
    /// The `group` scalar, trimmed, if it has one.
    pub group: Option<String>,
    /// Every other key with a scalar under it, in the order written: the
    /// node's attributes.
    pub attributes: Vec<(String, Scalar)>,
    /// Each listed attribute -- see [`LISTED`] -- with its sequence, in the
    /// order written.
    pub listed: Vec<(String, Vec<String>)>,
    /// The `world-out` sequence: each `node.name` its readings go to.
    pub world_out: Vec<String>,
    /// The `moc-out` sequence.
    pub moc_out: Vec<String>,
    /// The `world-in` sequence: the names a groundward line may arrive by.
    pub world_in: Vec<String>,
    /// The `moc-in` sequence.
    pub moc_in: Vec<String>,
}

/// An entry of a node section: a mapping of one key, `type i2c`, to the
/// sequence of its nodes.
pub struct TypedParts<H: Handler + ?Sized> {
    /// The section it is in.
    pub section: Section,
    /// The key, as written: `type i2c`.
    pub key: String,
    /// The type the key names: `i2c`.
    pub node_type: String,
    /// What was made of each node, in the order written.
    pub nodes: Vec<H::Node>,
}

/// An entry of `commands`: `- { from: gateway, sets: thermostat.setpoint }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandParts {
    /// The `from` scalar: the gateway node the command arrives on.
    pub from: String,
    /// The `sets` scalar: `node.attribute`.
    pub sets: String,
}

/// An entry of the editor's `nodes`: `- { node: temp_1, x: 34, y: 34 }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedParts {
    /// The `node` scalar.
    pub node: String,
    /// The `x` scalar, read.
    pub x: i32,
    /// The `y` scalar, read.
    pub y: i32,
}

/// An entry of the editor's `set-aside`: `- { node: s, concern: unread }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsideParts {
    /// The `node` scalar.
    pub node: String,
    /// The `concern` scalar.
    pub concern: String,
}

/// The editor's `tcs-cfge` section.
pub struct EditorParts<H: Handler + ?Sized> {
    /// What was made of each entry of `nodes`.
    pub nodes: Vec<H::Placed>,
    /// What was made of each entry of `set-aside`.
    pub set_aside: Vec<H::Aside>,
}

/// The whole file: the top-level mapping, each section once.
pub struct FileParts<H: Handler + ?Sized> {
    /// The `description` scalar.
    pub description: Option<String>,
    /// What was made of each entry of `include`.
    pub include: Vec<H::Include>,
    /// What was made of `exports`, where the file has it.
    pub exports: Option<H::Exports>,
    /// What was made of each entry of `tcspecial`, where the file has the
    /// section.
    pub tcspecial: Option<Vec<H::Setting>>,
    /// What was made of each entry of `device_groups`.
    pub device_groups: Vec<H::Group>,
    /// What was made of each entry of `gateways`.
    pub gateways: Vec<H::Typed>,
    /// What was made of each entry of `vehicle`.
    pub vehicle: Vec<H::Typed>,
    /// What was made of each entry of `devices`.
    pub devices: Vec<H::Typed>,
    /// What was made of each entry of `commands`.
    pub commands: Vec<H::Command>,
    /// What was made of `tcs-cfge`, where the file has it.
    pub editor: Option<H::Editor>,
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
            key: self.key,
            node_type: self.node_type,
            nodes: self.nodes,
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
        }
    }
}

/// Reads a YAML configuration file through a handler.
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
/// [`TcsError::Yaml`], with the path of keys and the line, for text that is
/// not YAML, a file not in a configuration's shape, and a handler's refusal.
pub fn parse<H: Handler>(text: &str, handler: &mut H) -> TcsResult<H::File> {
    FileSeed(handler)
        .deserialize(serde_norway::Deserializer::from_str(text))
        .map_err(TcsError::from)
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
            name: parts.subdiagram,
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
            Setting::Scalar(value) => Parameter::Value(value),
            Setting::Mapping(values) => {
                Parameter::Group(values.into_iter().collect())
            }
        };
        Ok((parts.key, value))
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
            node_type: parts.node_type,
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
        Ok(super::placed(parts.node, parts.x, parts.y))
    }

    /// Makes a concern set aside.
    fn aside(&mut self, parts: AsideParts) -> Made<Aside> {
        Ok(Aside {
            node: parts.node,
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

    /// Makes the file. YAML names no schema, so the XML's two attributes
    /// are empty.
    fn file(&mut self, parts: FileParts<Self>) -> Made<GraphFile> {
        Ok(GraphFile {
            description: parts.description,
            xml_schema_namespace: None,
            xml_schema_location: None,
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
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn include(&mut self, v: &Include) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees the exports, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn exports(&mut self, v: &Exports) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees an entry of the `tcspecial` section, its key and value, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn setting(&mut self, v: &(String, Parameter)) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a device group, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn group(&mut self, v: &Group) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a node, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn node(&mut self, v: &NodeFile) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a type's group of nodes, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn typed(&mut self, v: &Typed) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a command binding, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn command(&mut self, v: &CommandBinding) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a node's place in the editor, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn placed(&mut self, v: &Placed) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a concern the editor sets aside, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn aside(&mut self, v: &Aside) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees the editor's section, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn editor(&mut self, v: &TcsCfge) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees the whole file, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn file(&mut self, v: &GraphFile) -> Made<()> {
        let _ = v;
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
        let v = Tree.include(parts)?;
        self.0.include(&v)?;
        Ok(v)
    }

    /// Makes the exports as [`Tree`] does, and shows it to the observer.
    fn exports(&mut self, parts: ExportsParts) -> Made<Exports> {
        let v = Tree.exports(parts)?;
        self.0.exports(&v)?;
        Ok(v)
    }

    /// Makes an entry of the `tcspecial` section, its key and value as [`Tree`]
    /// does, and shows it to the observer.
    fn setting(&mut self, parts: SettingParts) -> Made<(String, Parameter)> {
        let v = Tree.setting(parts)?;
        self.0.setting(&v)?;
        Ok(v)
    }

    /// Makes a device group as [`Tree`] does, and shows it to the observer.
    fn group(&mut self, parts: GroupParts) -> Made<Group> {
        let v = Tree.group(parts)?;
        self.0.group(&v)?;
        Ok(v)
    }

    /// Makes a node as [`Tree`] does, and shows it to the observer.
    fn node(&mut self, parts: NodeParts) -> Made<NodeFile> {
        let v = Tree.node(parts)?;
        self.0.node(&v)?;
        Ok(v)
    }

    /// Makes a type's group of nodes as [`Tree`] does, and shows it to the
    /// observer.
    fn typed(&mut self, parts: TypedParts<Self>) -> Made<Typed> {
        let v = Tree.typed(parts.retyped())?;
        self.0.typed(&v)?;
        Ok(v)
    }

    /// Makes a command binding as [`Tree`] does, and shows it to the observer.
    fn command(&mut self, parts: CommandParts) -> Made<CommandBinding> {
        let v = Tree.command(parts)?;
        self.0.command(&v)?;
        Ok(v)
    }

    /// Makes a node's place in the editor as [`Tree`] does, and shows it to the
    /// observer.
    fn placed(&mut self, parts: PlacedParts) -> Made<Placed> {
        let v = Tree.placed(parts)?;
        self.0.placed(&v)?;
        Ok(v)
    }

    /// Makes a concern the editor sets aside as [`Tree`] does, and shows it to
    /// the observer.
    fn aside(&mut self, parts: AsideParts) -> Made<Aside> {
        let v = Tree.aside(parts)?;
        self.0.aside(&v)?;
        Ok(v)
    }

    /// Makes the editor's section as [`Tree`] does, and shows it to the
    /// observer.
    fn editor(&mut self, parts: EditorParts<Self>) -> Made<TcsCfge> {
        let v = Tree.editor(parts.retyped())?;
        self.0.editor(&v)?;
        Ok(v)
    }

    /// Makes the whole file as [`Tree`] does, and shows it to the observer.
    fn file(&mut self, parts: FileParts<Self>) -> Made<GraphFile> {
        let v = Tree.file(parts.retyped())?;
        self.0.file(&v)?;
        Ok(v)
    }
}

/// Turns a message into the error a visitor returns, which the parser puts
/// the path and the line beside.
///
/// # Arguments
///
/// * `why` - The message.
///
/// # Returns
///
/// The error.
pub(crate) fn refuse<E: de::Error>(why: impl fmt::Display) -> E {
    E::custom(why)
}

/// Reads the next key of a mapping, refusing it as it is read where a check
/// says so: a refusal made while the key is read is one the parser puts the
/// key's own line beside, which one made after it is not given.
///
/// # Arguments
///
/// * `map`   - The mapping.
/// * `check` - What says whether the key may be there.
///
/// # Returns
///
/// The key, or `None` at the mapping's end.
///
/// # Errors
///
/// The check's refusal, and the parser's.
pub(crate) fn checked_key<'de, A: MapAccess<'de>>(
    map: &mut A,
    check: impl FnOnce(&str) -> Result<(), String>,
) -> Result<Option<String>, A::Error> {
    map.next_key_seed(CheckedKey(check))
}

/// A key, and what checks it: see [`checked_key`].
struct CheckedKey<F>(F);

impl<'de, F: FnOnce(&str) -> Result<(), String>> DeserializeSeed<'de>
    for CheckedKey<F>
{
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<String, D::Error> {
        d.deserialize_str(self)
    }
}

impl<'de, F: FnOnce(&str) -> Result<(), String>> Visitor<'de>
    for CheckedKey<F>
{
    type Value = String;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a key")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
        (self.0)(v).map_err(refuse)?;
        Ok(v.to_string())
    }
}

/// Takes a key of a mapping that may say each of its keys once.
///
/// # Arguments
///
/// * `seen` - The keys read so far.
/// * `key`  - The next.
/// * `what` - What the mapping is, for the message: `"temp_1"`, `an
///            include`.
///
/// # Errors
///
/// A message for a key said before.
pub(crate) fn once<E: de::Error>(
    seen: &mut BTreeSet<String>,
    key: &str,
    what: &str,
) -> Result<(), E> {
    if seen.insert(key.to_string()) {
        Ok(())
    } else {
        Err(refuse(format!("{what} states {key} twice")))
    }
}

/// One scalar, as text: a string, or a number or boolean as YAML spelled it.
/// A key with nothing after it is no value, which is `None`.
pub(crate) struct Value<'a> {
    /// What the value is, for the message refusing a mapping or a sequence.
    pub(crate) what: &'a str,
}

impl<'de> DeserializeSeed<'de> for Value<'_> {
    type Value = Option<String>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Option<String>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Value<'_> {
    type Value = Option<String>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}, a single value", self.what)
    }

    /// Text, refused with a space around it: see [`untrimmed`].
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Option<String>, E> {
        untrimmed(self.what, v).map_err(refuse)?;
        Ok(Some(v.to_string()))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Option<String>, E> {
        Ok(Some(v.to_string()))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Option<String>, E> {
        Ok(Some(v.to_string()))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Option<String>, E> {
        Ok(Some(v.to_string()))
    }

    /// Reached only by a YAML 1.1 reader folding yes/no/on/off to a
    /// boolean: put back as written, so the field's own rule reports it.
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Option<String>, E> {
        Ok(Some(v.to_string()))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Option<String>, E> {
        Ok(None)
    }

    fn visit_none<E: de::Error>(self) -> Result<Option<String>, E> {
        Ok(None)
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        _: A,
    ) -> Result<Option<String>, A::Error> {
        Err(refuse(format!(
            "{} is one value, and this is a list",
            self.what
        )))
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        _: A,
    ) -> Result<Option<String>, A::Error> {
        Err(refuse(format!(
            "{} is one value, and this is a mapping",
            self.what
        )))
    }
}

/// A description: prose, read as text and trimmed, since a YAML block
/// scalar ends with a line break and the words are what matter. Unlike a
/// [`Value`], a space around it is not refused.
pub(crate) struct Prose<'a> {
    /// What the description is of, for the message refusing anything but
    /// text.
    pub(crate) what: &'a str,
}

impl<'de> DeserializeSeed<'de> for Prose<'_> {
    type Value = Option<String>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Option<String>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Prose<'_> {
    type Value = Option<String>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}, some text", self.what)
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Option<String>, E> {
        Ok(Some(v.trim().to_string()))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Option<String>, E> {
        Ok(Some(v.to_string()))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Option<String>, E> {
        Ok(Some(v.to_string()))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Option<String>, E> {
        Ok(Some(v.to_string()))
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Option<String>, E> {
        Ok(Some(v.to_string()))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Option<String>, E> {
        Ok(None)
    }

    fn visit_none<E: de::Error>(self) -> Result<Option<String>, E> {
        Ok(None)
    }
}

/// Reads a scalar that must be there.
///
/// # Arguments
///
/// * `map`  - The mapping, at the key's value.
/// * `what` - What the value is, for the messages.
///
/// # Returns
///
/// The text, trimmed.
///
/// # Errors
///
/// A mapping, a sequence, or nothing.
pub(crate) fn required<'de, A: MapAccess<'de>>(
    map: &mut A,
    what: &str,
) -> Result<String, A::Error> {
    match map.next_value_seed(Value { what })? {
        Some(text) => Ok(text.trim().to_string()),
        None => Err(refuse(format!("{what} has no value"))),
    }
}

/// A sequence of scalars, or one scalar, which is a sequence of one; a key
/// with nothing after it is an empty sequence.
pub(crate) struct Values<'a> {
    /// What the sequence is, for the messages.
    pub(crate) what: &'a str,
}

impl<'de> DeserializeSeed<'de> for Values<'_> {
    type Value = Vec<String>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Vec<String>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Values<'_> {
    type Value = Vec<String>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}, a value or a list of them", self.what)
    }

    /// Text, refused with a space around it: see [`untrimmed`].
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Vec<String>, E> {
        untrimmed(self.what, v).map_err(refuse)?;
        Ok(vec![v.to_string()])
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Vec<String>, E> {
        Ok(vec![v.to_string()])
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Vec<String>, E> {
        Ok(vec![v.to_string()])
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Vec<String>, E> {
        Ok(vec![v.to_string()])
    }

    /// A YAML boolean, kept as its word so that whoever asked for the list
    /// can say why it is not one.
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Vec<String>, E> {
        Ok(vec![v.to_string()])
    }

    fn visit_unit<E: de::Error>(self) -> Result<Vec<String>, E> {
        Ok(Vec::new())
    }

    fn visit_none<E: de::Error>(self) -> Result<Vec<String>, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Vec<String>, A::Error> {
        let mut all = Vec::new();
        while let Some(one) =
            seq.next_element_seed(Value { what: self.what })?
        {
            match one {
                Some(one) => all.push(one),
                None => {
                    return Err(refuse(format!(
                        "{} has an entry with nothing in it",
                        self.what
                    )))
                }
            }
        }
        Ok(all)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        _: A,
    ) -> Result<Vec<String>, A::Error> {
        Err(refuse(format!(
            "{} is a list of values, and this is a mapping",
            self.what
        )))
    }
}

/// A list of records: a sequence of mappings of scalars, such as
/// `- { register: "0x02", bytes: 2 }`. See `crate::graph::RECORDS`.
struct Records<'a> {
    /// The list, for the messages.
    what: &'a str,
}

impl<'de> DeserializeSeed<'de> for Records<'_> {
    type Value = Vec<Vec<(String, String)>>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Records<'_> {
    type Value = Vec<Vec<(String, String)>>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}, a list of entries, each a mapping", self.what)
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut all = Vec::new();
        while let Some(one) =
            seq.next_element_seed(Record { what: self.what })?
        {
            all.push(one);
        }
        Ok(all)
    }
}

/// One record of a list: a mapping of scalars.
struct Record<'a> {
    /// The list it is in, for the messages.
    what: &'a str,
}

impl<'de> DeserializeSeed<'de> for Record<'_> {
    type Value = Vec<(String, String)>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Record<'_> {
    type Value = Vec<(String, String)>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "an entry of {}, a mapping such as {{ register: \"0x02\", \
             bytes: 2 }}",
            self.what
        )
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let mut fields = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            let what = format!("{}'s {key}", self.what);
            let value = required(&mut map, &what)?;
            fields.push((key, value));
        }
        Ok(fields)
    }
}

/// A data source's destinations: `node.name`, or a sequence of them.
struct Links;

impl<'de> DeserializeSeed<'de> for Links {
    type Value = Vec<String>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Vec<String>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Links {
    type Value = Vec<String>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a destination, or a list of them")
    }

    /// A destination, refused with a space around it: see [`untrimmed`].
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Vec<String>, E> {
        untrimmed("a destination", v).map_err(refuse)?;
        Ok(vec![v.to_string()])
    }

    fn visit_unit<E: de::Error>(self) -> Result<Vec<String>, E> {
        Ok(Vec::new())
    }

    fn visit_none<E: de::Error>(self) -> Result<Vec<String>, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Vec<String>, A::Error> {
        let mut all = Vec::new();
        while let Some(one) = seq.next_element_seed(Link)? {
            all.push(one);
        }
        Ok(all)
    }

    /// An entry naming a `target`, as a destination was once written, told
    /// the shape now.
    fn visit_map<A: MapAccess<'de>>(
        self,
        map: A,
    ) -> Result<Vec<String>, A::Error> {
        Err(entry_refused(map))
    }
}

/// One destination of a sequence of them.
struct Link;

impl<'de> DeserializeSeed<'de> for Link {
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<String, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Link {
    type Value = String;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a destination, `node.name`")
    }

    /// A destination, refused with a space around it: see [`untrimmed`].
    fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
        untrimmed("a destination", v).map_err(refuse)?;
        Ok(v.to_string())
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<String, A::Error> {
        Err(entry_refused(map))
    }
}

/// Refuses a destination written as an entry, saying how one is written.
///
/// # Arguments
///
/// * `map` - The entry.
///
/// # Returns
///
/// The error, naming the entry's first key.
fn entry_refused<'de, A: MapAccess<'de>>(mut map: A) -> A::Error {
    match map.next_key::<String>() {
        Ok(Some(said)) => refuse(destination_entry(&said)),
        Ok(None) => refuse(NO_DESTINATION),
        Err(e) => e,
    }
}

/// The top-level mapping.
struct FileSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for FileSeed<'_, H> {
    type Value = H::File;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<H::File, D::Error> {
        d.deserialize_any(self)
    }
}

impl<H: Handler> FileSeed<'_, H> {
    /// Makes the file of its sections.
    ///
    /// # Arguments
    ///
    /// * `parts` - The sections.
    ///
    /// # Returns
    ///
    /// What the handler made of the file.
    ///
    /// # Errors
    ///
    /// The handler's refusal.
    fn made<E: de::Error>(self, parts: FileParts<H>) -> Result<H::File, E> {
        self.0.file(parts).map_err(refuse)
    }
}

impl<'de, H: Handler> Visitor<'de> for FileSeed<'_, H> {
    type Value = H::File;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a configuration: a mapping of its sections")
    }

    /// A file with nothing in it, which says nothing.
    fn visit_none<E: de::Error>(self) -> Result<H::File, E> {
        self.visit_unit()
    }

    /// The same, where the parser offers it as a unit.
    fn visit_unit<E: de::Error>(self) -> Result<H::File, E> {
        self.made(FileParts {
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
        })
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<H::File, A::Error> {
        let mut parts = FileParts {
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
        };
        let mut seen = BTreeSet::new();
        let h = self.0;
        while let Some(key) = checked_key(&mut map, |key| {
            if !super::SECTIONS.contains(&key) {
                return Err(unknown_section(key));
            }
            if !seen.insert(key.to_string()) {
                return Err(section_twice(key));
            }
            Ok(())
        })? {
            match key.as_str() {
                "description" => {
                    parts.description = map.next_value_seed(Prose {
                        what: "the description",
                    })?;
                }
                "include" => {
                    parts.include = map.next_value_seed(Includes(&mut *h))?
                }
                "exports" => {
                    parts.exports = map.next_value_seed(ExportsSeed(&mut *h))?
                }
                "tcspecial" => {
                    parts.tcspecial =
                        map.next_value_seed(SettingsSeed(&mut *h))?
                }
                "device_groups" => {
                    parts.device_groups =
                        map.next_value_seed(GroupsSeed(&mut *h))?
                }
                "gateways" => {
                    parts.gateways = map.next_value_seed(SectionSeed {
                        h: &mut *h,
                        section: Section::Gateway,
                    })?
                }
                "vehicle" => {
                    parts.vehicle = map.next_value_seed(SectionSeed {
                        h: &mut *h,
                        section: Section::Vehicle,
                    })?
                }
                "devices" => {
                    parts.devices = map.next_value_seed(SectionSeed {
                        h: &mut *h,
                        section: Section::Devices,
                    })?
                }
                "commands" => {
                    parts.commands =
                        map.next_value_seed(CommandsSeed(&mut *h))?
                }
                _ => parts.editor = map.next_value_seed(EditorSeed(&mut *h))?,
            }
        }
        FileSeed(h).made(parts)
    }
}

/// The `include` list.
struct Includes<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for Includes<'_, H> {
    type Value = Vec<H::Include>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Vec<H::Include>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for Includes<'_, H> {
    type Value = Vec<H::Include>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of includes, each `- subdiagram: <name>`")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Vec<H::Include>, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Vec<H::Include>, A::Error> {
        let mut all = Vec::new();
        while let Some(one) =
            seq.next_element_seed(IncludeSeed(&mut *self.0))?
        {
            all.push(one);
        }
        Ok(all)
    }
}

/// One entry of the `include` list.
struct IncludeSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for IncludeSeed<'_, H> {
    type Value = H::Include;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<H::Include, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for IncludeSeed<'_, H> {
    type Value = H::Include;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an include, `- subdiagram: <name>` with `path:` under it")
    }

    /// A bare path, as an include once was, refused by name.
    fn visit_str<E: de::Error>(self, v: &str) -> Result<H::Include, E> {
        Err(refuse(bare_include(v)))
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<H::Include, A::Error> {
        let mut name = None;
        let mut path = None;
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            once(&mut seen, &key, "an include")?;
            match key.as_str() {
                "subdiagram" => {
                    name = map.next_value_seed(Value {
                        what: "the subdiagram's name",
                    })?
                }
                "path" => {
                    path = map.next_value_seed(Value {
                        what: "the include's path",
                    })?
                }
                _ => {
                    return Err(refuse(format!(
                        "an include says subdiagram and path, and not {key}"
                    )))
                }
            }
        }
        let (subdiagram, path) = include_of(name, path).map_err(refuse)?;
        self.0
            .include(IncludeParts { subdiagram, path })
            .map_err(refuse)
    }
}

/// The `exports` section.
struct ExportsSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for ExportsSeed<'_, H> {
    type Value = Option<H::Exports>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Option<H::Exports>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for ExportsSeed<'_, H> {
    type Value = Option<H::Exports>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the exports: a list of nodes under each terminal")
    }

    /// The section's key with nothing after it, which is no section.
    fn visit_unit<E: de::Error>(self) -> Result<Option<H::Exports>, E> {
        Ok(None)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Option<H::Exports>, A::Error> {
        let mut parts = ExportsParts::default();
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            once(&mut seen, &key, "exports")?;
            let list = match key.as_str() {
                "world-in" => &mut parts.world_in,
                "world-out" => &mut parts.world_out,
                "moc-in" => &mut parts.moc_in,
                "moc-out" => &mut parts.moc_out,
                _ => return Err(refuse(not_a_terminal(&key))),
            };
            *list = map
                .next_value_seed(Values {
                    what: "an exported node",
                })?
                .into_iter()
                .map(|node| node.trim().to_string())
                .collect();
        }
        self.0.exports(parts).map(Some).map_err(refuse)
    }
}

/// The `tcspecial` section.
struct SettingsSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for SettingsSeed<'_, H> {
    type Value = Option<Vec<H::Setting>>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for SettingsSeed<'_, H> {
    type Value = Option<Vec<H::Setting>>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the tcspecial section: a mapping of its settings")
    }

    /// The section's key with nothing after it, which is no section.
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let mut all = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            once(&mut seen, &key, "the tcspecial section")?;
            let value = map.next_value_seed(SettingValue { key: &key })?;
            all.push(
                self.0
                    .setting(SettingParts { key, value })
                    .map_err(refuse)?,
            );
        }
        Ok(Some(all))
    }
}

/// What one key of the `tcspecial` section holds.
struct SettingValue<'a> {
    /// The key, for the messages.
    key: &'a str,
}

impl<'de> DeserializeSeed<'de> for SettingValue<'_> {
    type Value = Setting;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Setting, D::Error> {
        d.deserialize_any(self)
    }
}

impl SettingValue<'_> {
    /// Makes a scalar setting of text.
    ///
    /// # Arguments
    ///
    /// * `text` - The text.
    ///
    /// # Returns
    ///
    /// The setting.
    fn scalar(text: impl Into<String>) -> Setting {
        Setting::Scalar(Scalar::of(text))
    }
}

impl<'de> Visitor<'de> for SettingValue<'_> {
    type Value = Setting;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}, a value or a mapping of values", self.key)
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Setting, E> {
        untrimmed(self.key, v).map_err(refuse)?;
        Ok(Self::scalar(v))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Setting, E> {
        Ok(Self::scalar(v.to_string()))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Setting, E> {
        Ok(Self::scalar(v.to_string()))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Setting, E> {
        Ok(Self::scalar(v.to_string()))
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Setting, E> {
        Ok(Self::scalar(v.to_string()))
    }

    /// A key with nothing after it: a question not yet answered, which the
    /// section's own rules say what to do about.
    fn visit_unit<E: de::Error>(self) -> Result<Setting, E> {
        Ok(Self::scalar(""))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<Setting, A::Error> {
        Err(refuse(format!(
            "{} is a value or a mapping of values, and this is a list",
            self.key
        )))
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Setting, A::Error> {
        let mut all = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            once(&mut seen, &key, self.key)?;
            let what = format!("{}.{key}", self.key);
            let value = map.next_value_seed(Value { what: &what })?;
            all.push((key, Scalar::of(value.unwrap_or_default())));
        }
        Ok(Setting::Mapping(all))
    }
}

/// The `device_groups` list.
struct GroupsSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for GroupsSeed<'_, H> {
    type Value = Vec<H::Group>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Vec<H::Group>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for GroupsSeed<'_, H> {
    type Value = Vec<H::Group>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of device groups, each `- name: <name>`")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Vec<H::Group>, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Vec<H::Group>, A::Error> {
        let mut all = Vec::new();
        while let Some(parts) = seq.next_element_seed(Pair {
            what: "a device group",
            first: "name",
            second: "polling_interval",
        })? {
            let (name, polling_interval) = parts;
            all.push(
                self.0
                    .group(GroupParts {
                        name,
                        polling_interval,
                    })
                    .map_err(refuse)?,
            );
        }
        Ok(all)
    }
}

/// The `commands` list.
struct CommandsSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for CommandsSeed<'_, H> {
    type Value = Vec<H::Command>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Vec<H::Command>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for CommandsSeed<'_, H> {
    type Value = Vec<H::Command>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of commands, each `- { from: ..., sets: ... }`")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Vec<H::Command>, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Vec<H::Command>, A::Error> {
        let mut all = Vec::new();
        while let Some((from, sets)) = seq.next_element_seed(Pair {
            what: "a command",
            first: "from",
            second: "sets",
        })? {
            all.push(
                self.0
                    .command(CommandParts { from, sets })
                    .map_err(refuse)?,
            );
        }
        Ok(all)
    }
}

/// A mapping of exactly two keys, each with a scalar: a device group's
/// `name` and `polling_interval`, a command's `from` and `sets`.
struct Pair {
    /// What the mapping is, for the messages.
    what: &'static str,
    /// The first key.
    first: &'static str,
    /// The second.
    second: &'static str,
}

impl<'de> DeserializeSeed<'de> for Pair {
    type Value = (String, String);

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<(String, String), D::Error> {
        d.deserialize_any(self)
    }
}

impl Pair {
    /// Says how the mapping is written, for a message.
    ///
    /// # Returns
    ///
    /// `- { name: ..., polling_interval: ... }`.
    fn spelled(&self) -> String {
        format!("`- {{ {}: ..., {}: ... }}`", self.first, self.second)
    }
}

impl<'de> Visitor<'de> for Pair {
    type Value = (String, String);

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}, written {}", self.what, self.spelled())
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<(String, String), A::Error> {
        let mut first = None;
        let mut second = None;
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            once(&mut seen, &key, self.what)?;
            let what = format!("the {key} of {}", self.what);
            if key == self.first {
                first = Some(required(&mut map, &what)?);
            } else if key == self.second {
                second = Some(required(&mut map, &what)?);
            } else {
                return Err(refuse(format!(
                    "{} is written {}, and this one says {key}",
                    self.what,
                    self.spelled()
                )));
            }
        }
        match (first, second) {
            (Some(first), Some(second)) => Ok((first, second)),
            (first, _) => Err(refuse(format!(
                "{} says no {}: write it as {}",
                self.what,
                if first.is_none() {
                    self.first
                } else {
                    self.second
                },
                self.spelled()
            ))),
        }
    }
}

/// One section of nodes: `gateways`, `vehicle` or `devices`.
struct SectionSeed<'h, H> {
    /// The handler.
    h: &'h mut H,
    /// Which section.
    section: Section,
}

impl<'de, H: Handler> DeserializeSeed<'de> for SectionSeed<'_, H> {
    type Value = Vec<H::Typed>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Vec<H::Typed>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for SectionSeed<'_, H> {
    type Value = Vec<H::Typed>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "the {} section's types and their nodes",
            self.section.name()
        )
    }

    /// A section written with nothing in it.
    fn visit_unit<E: de::Error>(self) -> Result<Vec<H::Typed>, E> {
        Ok(Vec::new())
    }

    /// The same, written as an empty string, which is how an empty section
    /// was once written; anything else in a string is no section.
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Vec<H::Typed>, E> {
        if v.trim().is_empty() {
            return Ok(Vec::new());
        }
        Err(refuse(format!(
            "{} holds types and their nodes, not \"{v}\"",
            self.section.name()
        )))
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Vec<H::Typed>, A::Error> {
        let mut all = Vec::new();
        let mut types = BTreeSet::new();
        while let Some(one) = seq.next_element_seed(TypeSeed {
            h: &mut *self.h,
            section: self.section,
            types: &mut types,
        })? {
            all.push(one);
        }
        Ok(all)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        _: A,
    ) -> Result<Vec<H::Typed>, A::Error> {
        Err(refuse(format!(
            "{} is a list of types, each `- type {}:` with its nodes under \
             it, and this is a mapping",
            self.section.name(),
            types_in(self.section).first().copied().unwrap_or("i2c")
        )))
    }
}

/// One entry of a section: `type X:` and its list of nodes.
struct TypeSeed<'h, 't, H> {
    /// The handler.
    h: &'h mut H,
    /// The section it is in.
    section: Section,
    /// The types the section has grouped so far, to refuse one grouped
    /// twice.
    types: &'t mut BTreeSet<String>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for TypeSeed<'_, '_, H> {
    type Value = H::Typed;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<H::Typed, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for TypeSeed<'_, '_, H> {
    type Value = H::Typed;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "an entry of {} naming a type, as `type i2c:`, with its nodes \
             under it",
            self.section.name()
        )
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<H::Typed, A::Error> {
        let section = self.section;
        let Some(key) = map.next_key::<String>()? else {
            return Err(refuse(format!(
                "an entry of {} is empty: it names a type, as `- type {}:`, \
                 with its nodes under it",
                section.name(),
                types_in(section).first().copied().unwrap_or("i2c")
            )));
        };
        let node_type = type_in_key(section, &key).map_err(refuse)?;
        if !self.types.insert(node_type.clone()) {
            return Err(refuse(type_twice(&node_type, section.name())));
        }
        let nodes = map.next_value_seed(NodesSeed {
            h: &mut *self.h,
            section,
            node_type: &node_type,
        })?;
        if let Some(more) = map.next_key::<String>()? {
            return Err(refuse(format!(
                "the entry for type {node_type} says {more} as well: an \
                 entry of {} names one type, and its nodes are the list \
                 under it",
                section.name()
            )));
        }
        if nodes.is_empty() {
            return Err(refuse(format!(
                "type {node_type} in {} has no nodes under it: write its \
                 nodes, or leave the type out",
                section.name()
            )));
        }
        self.h
            .typed(TypedParts {
                section,
                key,
                node_type,
                nodes,
            })
            .map_err(refuse)
    }
}

/// Reads the type a section entry's key names: `type`, one space, and the
/// type.
///
/// # Arguments
///
/// * `section` - The section the entry is in.
/// * `key`     - The key.
///
/// # Returns
///
/// The type.
///
/// # Errors
///
/// A message for a key that is not the word `type`, one space and a type of
/// the section's.
fn type_in_key(section: Section, key: &str) -> Result<String, String> {
    let Some(named) = key.strip_prefix("type ") else {
        return Err(format!(
            "\"{key}\" is not a type: each entry of {} is the word type, a \
             space and the type its nodes are, as `- type {}:`",
            section.name(),
            types_in(section).first().copied().unwrap_or("i2c")
        ));
    };
    if named.starts_with(char::is_whitespace) {
        return Err(format!(
            "\"{key}\" has more than one space after type: write one, as \
             `type {}`",
            named.trim()
        ));
    }
    type_of_section(section, named)?;
    Ok(named.to_string())
}

/// The list of nodes under a type.
struct NodesSeed<'h, 'n, H> {
    /// The handler.
    h: &'h mut H,
    /// The section they are in.
    section: Section,
    /// Their type.
    node_type: &'n str,
}

impl<'de, H: Handler> DeserializeSeed<'de> for NodesSeed<'_, '_, H> {
    type Value = Vec<H::Node>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Vec<H::Node>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for NodesSeed<'_, '_, H> {
    type Value = Vec<H::Node>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "the list of {} nodes, each `- {}: <name>`",
            self.node_type,
            self.section.node_word()
        )
    }

    /// No nodes, which the type refuses with a message of its own.
    fn visit_unit<E: de::Error>(self) -> Result<Vec<H::Node>, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Vec<H::Node>, A::Error> {
        let mut all = Vec::new();
        // A hardware type's nodes are under its makers, each maker's under
        // its parts: the layers are read here and the nodes come out of
        // them in one list, each knowing its part.
        if let Some(kind) = hardware_kind(self.node_type) {
            let mut makers = BTreeSet::new();
            while let Some(()) = seq.next_element_seed(MakerSeed {
                h: &mut *self.h,
                section: self.section,
                node_type: self.node_type,
                kind,
                makers: &mut makers,
                all: &mut all,
            })? {}
            return Ok(all);
        }
        while let Some(entry) = seq.next_element_seed(NodeSeed {
            h: &mut *self.h,
            section: self.section,
            node_type: self.node_type,
            part: None,
            datasheet: None,
        })? {
            // No datasheet entry is taken where there is no part, so each
            // is a node.
            if let Listed::Node(node) = entry {
                all.push(node);
            }
        }
        Ok(all)
    }
}

/// Reads the name a maker's or a part's key gives: the word, one space and
/// the name, as `manufacturer ti` or `part ina226`.
///
/// # Arguments
///
/// * `word` - `manufacturer` or `part`.
/// * `key`  - The key.
///
/// # Returns
///
/// The name, or `None` where the key does not begin with the word and a
/// space.
///
/// # Errors
///
/// A message for more than one space after the word.
fn layer_in_key<'k>(
    word: &str,
    key: &'k str,
) -> Option<Result<&'k str, String>> {
    let named = key.strip_prefix(word)?.strip_prefix(' ')?;
    if named.starts_with(char::is_whitespace) {
        return Some(Err(format!(
            "\"{key}\" has more than one space after {word}: write one, as \
             `{word} {}`",
            named.trim()
        )));
    }
    Some(Ok(named))
}

/// One maker of a hardware type: `- manufacturer ti:` and its parts.
struct MakerSeed<'h, 'm, H: Handler> {
    /// The handler.
    h: &'h mut H,
    /// The section it is in.
    section: Section,
    /// The type it is under.
    node_type: &'m str,
    /// That type's kind.
    kind: DHType,
    /// The makers this type has had so far, to refuse one written twice.
    makers: &'m mut BTreeSet<String>,
    /// Every node of the type so far, which this maker's are added to.
    all: &'m mut Vec<H::Node>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for MakerSeed<'_, '_, H> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for MakerSeed<'_, '_, H> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "a maker of {} parts, as `- manufacturer ti:`, with its parts \
             under it",
            self.node_type
        )
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let node_type = self.node_type;
        let Some(key) = map.next_key::<String>()? else {
            return Err(refuse(format!(
                "an entry of type {node_type} is empty: a device is written \
                 under its maker and part, as `- manufacturer ti:` and `- \
                 part ina226:`, with its nodes under them"
            )));
        };
        let maker = match layer_in_key("manufacturer", &key) {
            Some(named) => named.map_err(refuse)?.to_string(),
            None => {
                return Err(refuse(not_under_a_part(
                    self.section,
                    node_type,
                    &key,
                )))
            }
        };
        if let Some(why) = chip::maker_refused(&maker) {
            return Err(refuse(why));
        }
        if !self.makers.insert(maker.clone()) {
            return Err(refuse(format!(
                "manufacturer {maker} is written twice under type \
                 {node_type}: put its parts under one"
            )));
        }
        let before = self.all.len();
        map.next_value_seed(PartsSeed {
            h: &mut *self.h,
            section: self.section,
            node_type,
            kind: self.kind,
            maker: &maker,
            all: &mut *self.all,
        })?;
        if let Some(more) = map.next_key::<String>()? {
            return Err(refuse(format!(
                "the entry for manufacturer {maker} says {more} as well: it \
                 names one maker, and its parts are the list under it"
            )));
        }
        if self.all.len() == before {
            return Err(refuse(format!(
                "manufacturer {maker} under type {node_type} has no parts \
                 under it: write its parts, or leave it out"
            )));
        }
        Ok(())
    }
}

/// What a hardware type's entry that is not a maker is told: a node written
/// straight under its type, or some other word.
///
/// # Arguments
///
/// * `section`   - The section.
/// * `node_type` - The type.
/// * `key`       - The entry's key.
///
/// # Returns
///
/// The message.
fn not_under_a_part(section: Section, node_type: &str, key: &str) -> String {
    if key == section.node_word() {
        format!(
            "{} {node_type} node is hardware, and is written under its maker \
             and part: `- manufacturer ti:`, then `- part ina226:`, then the \
             node. Where they are not known, write `- manufacturer {}:` and a \
             part number of its own, `- part {}1:`",
            article(node_type),
            chip::UNKNOWN,
            chip::UNK_PREFIX
        )
    } else {
        format!(
            "\"{key}\" is not a maker: each entry of a hardware type is the \
             word manufacturer, a space and the maker's name, as `- \
             manufacturer ti:`"
        )
    }
}

/// A maker's parts: the list under `- manufacturer ti:`.
struct PartsSeed<'h, 'm, H: Handler> {
    /// The handler.
    h: &'h mut H,
    /// The section.
    section: Section,
    /// The type.
    node_type: &'m str,
    /// Its kind.
    kind: DHType,
    /// The maker.
    maker: &'m str,
    /// Every node of the type so far.
    all: &'m mut Vec<H::Node>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for PartsSeed<'_, '_, H> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for PartsSeed<'_, '_, H> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "the list of manufacturer {}'s parts, each `- part <number>:`",
            self.maker
        )
    }

    /// No parts, which the maker refuses with a message of its own.
    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let mut parts = BTreeSet::new();
        while let Some(()) = seq.next_element_seed(PartSeed {
            h: &mut *self.h,
            section: self.section,
            node_type: self.node_type,
            kind: self.kind,
            maker: self.maker,
            parts: &mut parts,
            all: &mut *self.all,
        })? {}
        Ok(())
    }
}

/// One part of a maker: `- part ina226:` and its nodes.
struct PartSeed<'h, 'm, H: Handler> {
    /// The handler.
    h: &'h mut H,
    /// The section.
    section: Section,
    /// The type.
    node_type: &'m str,
    /// Its kind.
    kind: DHType,
    /// The maker.
    maker: &'m str,
    /// The maker's parts so far, to refuse one written twice.
    parts: &'m mut BTreeSet<String>,
    /// Every node of the type so far.
    all: &'m mut Vec<H::Node>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for PartSeed<'_, '_, H> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for PartSeed<'_, '_, H> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "a part of manufacturer {}, as `- part <number>:`, with its \
             nodes under it",
            self.maker
        )
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let maker = self.maker;
        let Some(key) = map.next_key::<String>()? else {
            return Err(refuse(format!(
                "an entry of manufacturer {maker} is empty: it names a part, \
                 as `- part <number>:`, with its nodes under it"
            )));
        };
        let number = match layer_in_key("part", &key) {
            Some(named) => named.map_err(refuse)?.to_string(),
            None => {
                return Err(refuse(format!(
                    "\"{key}\" is not a part: each entry of a maker is the \
                     word part, a space and the part number, as `- part \
                     ina226:`, or `- part {}1:` where the number is not \
                     known",
                    chip::UNK_PREFIX
                )))
            }
        };
        if let Some(why) = chip::part_refused(self.kind, maker, &number) {
            return Err(refuse(why));
        }
        if !self.parts.insert(number.clone()) {
            return Err(refuse(format!(
                "part {number} is written twice under manufacturer {maker}: \
                 put its nodes under one"
            )));
        }
        let part = PartOf {
            manufacturer: maker.to_string(),
            part: number.clone(),
        };
        let nodes = map.next_value_seed(PartNodesSeed {
            h: &mut *self.h,
            section: self.section,
            node_type: self.node_type,
            part: &part,
        })?;
        if let Some(more) = map.next_key::<String>()? {
            return Err(refuse(format!(
                "the entry for part {number} says {more} as well: it names \
                 one part, and its nodes are the list under it"
            )));
        }
        if nodes.is_empty() {
            return Err(refuse(format!(
                "part {number} under manufacturer {maker} has no nodes under \
                 it: write its nodes, or leave it out"
            )));
        }
        self.all.extend(nodes);
        Ok(())
    }
}

/// The nodes of one part: the list under `- part ina226:`.
struct PartNodesSeed<'h, 'n, H> {
    /// The handler.
    h: &'h mut H,
    /// The section.
    section: Section,
    /// Their type.
    node_type: &'n str,
    /// Their maker and part.
    part: &'n PartOf,
}

impl<'de, H: Handler> DeserializeSeed<'de> for PartNodesSeed<'_, '_, H> {
    type Value = Vec<H::Node>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Vec<H::Node>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for PartNodesSeed<'_, '_, H> {
    type Value = Vec<H::Node>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "the list of part {}'s nodes, each `- {}: <name>`",
            self.part.part,
            self.section.node_word()
        )
    }

    /// No nodes, which the part refuses with a message of its own.
    fn visit_unit<E: de::Error>(self) -> Result<Vec<H::Node>, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Vec<H::Node>, A::Error> {
        let part = self.part;
        let mut all = Vec::new();
        let mut datasheet: Option<String> = None;
        while let Some(entry) = seq.next_element_seed(NodeSeed {
            h: &mut *self.h,
            section: self.section,
            node_type: self.node_type,
            part: Some(part),
            datasheet: Some(datasheet.as_deref()),
        })? {
            match entry {
                Listed::Node(node) => all.push(node),
                // First, so that every node of the part is read knowing
                // it, and once.
                Listed::Datasheet(address) => {
                    if datasheet.is_some() || !all.is_empty() {
                        return Err(refuse(format!(
                            "part {}'s datasheet is written after its nodes \
                             or twice: write `- datasheet: <address>` once, \
                             first under `- part {}:`",
                            part.part, part.part
                        )));
                    }
                    if let Some(why) = chip::datasheet_refused(
                        &part.manufacturer,
                        &part.part,
                        &address,
                    ) {
                        return Err(refuse(why));
                    }
                    datasheet = Some(address);
                }
            }
        }
        Ok(all)
    }
}

/// One entry of a list of nodes: a node, or, first in a part's list, the
/// part's datasheet.
enum Listed<N> {
    /// A node, as the handler made it.
    Node(N),
    /// `- datasheet: <address>`, the address as written.
    Datasheet(String),
}

/// One node, of a type its entry has said; or, in a part's list, the
/// part's datasheet.
struct NodeSeed<'h, 'n, H> {
    /// The handler.
    h: &'h mut H,
    /// The section it is in.
    section: Section,
    /// Its type.
    node_type: &'n str,
    /// Its maker and part, for a hardware node.
    part: Option<&'n PartOf>,
    /// In a part's list, the datasheet its entry has given so far, if any:
    /// `Some` where an entry may be the datasheet, `None` elsewhere.
    datasheet: Option<Option<&'n str>>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for NodeSeed<'_, '_, H> {
    type Value = Listed<H::Node>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Listed<H::Node>, D::Error> {
        d.deserialize_map(self)
    }
}

impl<H> NodeSeed<'_, '_, H> {
    /// Says how a node of this section is written, for a message.
    ///
    /// # Returns
    ///
    /// `` `- device: <name>` ``.
    fn spelled(&self) -> String {
        format!("`- {}: <name>`", self.section.node_word())
    }
}

impl<'de, H: Handler> Visitor<'de> for NodeSeed<'_, '_, H> {
    type Value = Listed<H::Node>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "a {} node, written {}", self.node_type, self.spelled())
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Listed<H::Node>, A::Error> {
        let word = self.section.node_word();
        let node_type = self.node_type;
        let mut name: Option<String> = None;
        let mut group = None;
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut attributes = Vec::new();
        let mut listed = Vec::new();
        let mut world_out = Vec::new();
        let mut moc_out = Vec::new();
        let mut world_in = Vec::new();
        let mut moc_in = Vec::new();

        while let Some(key) = map.next_key::<String>()? {
            // A part's datasheet, `- datasheet: <address>`, an entry of its
            // own: the key alone in its entry, where a node's first key
            // is its name.
            if key == "datasheet" && seen.is_empty() && self.datasheet.is_some()
            {
                let address = map
                    .next_value_seed(Value {
                        what: "a datasheet",
                    })?
                    .unwrap_or_default();
                if let Some(more) = map.next_key::<String>()? {
                    return Err(refuse(format!(
                        "a part's datasheet is an entry of its own, \
                         `- datasheet: <address>`, and this one says {more} \
                         as well"
                    )));
                }
                return Ok(Listed::Datasheet(address.trim().to_string()));
            }
            let whom = who(name.as_deref(), node_type);
            once(&mut seen, &key, &whom)?;
            match key.as_str() {
                named if named == word => {
                    let said = map
                        .next_value_seed(Value {
                            what: "a node's name",
                        })?
                        .unwrap_or_default();
                    if said.trim().is_empty() {
                        return Err(refuse(format!(
                            "a {node_type} node has an empty name: every \
                             node is named, {}",
                            self.spelled()
                        )));
                    }
                    name = Some(said.trim().to_string());
                }
                // The words that name a node in the other sections: a node
                // written under the wrong word is told the right one.
                "gateway" | "compute" | "device" => {
                    return Err(refuse(format!(
                        "a node of the {} section is written {}, and this \
                         one is written `{key}:`",
                        self.section.name(),
                        self.spelled()
                    )));
                }
                "name" => {
                    return Err(refuse(format!(
                        "a node is named as {}, and not by `name:`",
                        self.spelled(),
                    )));
                }
                "type" => return Err(refuse(own_type(&whom))),
                // A maker or a part is a layer hardware is written under,
                // never a word of a node: here it is either a node that
                // is not hardware, or one written a level too deep.
                layer
                    if layer_in_key("manufacturer", layer).is_some()
                        || layer_in_key("part", layer).is_some() =>
                {
                    return Err(refuse(layer_on_node(&whom, node_type)));
                }
                "group" => {
                    group = map
                        .next_value_seed(Value {
                            what: "a node's group",
                        })?
                        .map(|group| group.trim().to_string());
                }
                "editor" => return Err(refuse(POSITION_ON_NODE)),
                "world-out" => world_out = map.next_value_seed(Links)?,
                "moc-out" => moc_out = map.next_value_seed(Links)?,
                "world-in" | "moc-in" => {
                    let names = map
                        .next_value_seed(Values { what: &key })?
                        .iter()
                        .map(|name| sink_name(&key, name))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(refuse)?;
                    if key == "world-in" {
                        world_in = names;
                    } else {
                        moc_in = names;
                    }
                }
                "inputs" => return Err(refuse(inputs_said(&whom))),
                recording if recorded(recording).is_some() => {
                    let record = recorded(recording).expect("a record list");
                    let each = map
                        .next_value_seed(Records { what: &key })?
                        .iter()
                        .map(|fields| record_text(&whom, record, fields))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(refuse)?;
                    listed.push((key, each));
                }
                listing if LISTED.contains(&listing) => {
                    let each = map
                        .next_value_seed(Values { what: &key })?
                        .iter()
                        .map(|one| listed_entry(&whom, &key, one))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(refuse)?;
                    listed.push((key, each));
                }
                // Everything else is an attribute of the node, which is
                // where a word nothing reads ends up -- and is refused by
                // name against what the type takes. See `reach::reach_of`.
                _ => {
                    let value = map
                        .next_value_seed(Value { what: &key })?
                        .unwrap_or_default();
                    attributes.push((key, Scalar::of(value)));
                }
            }
        }

        let Some(name) = name else {
            return Err(refuse(format!(
                "a {node_type} node has no name: write it as {}",
                self.spelled()
            )));
        };
        self.h
            .node(NodeParts {
                section: self.section,
                part: self.part.cloned(),
                datasheet: self.datasheet.flatten().map(str::to_string),
                node_type: node_type.to_string(),
                name,
                group,
                attributes,
                listed,
                world_out,
                moc_out,
                world_in,
                moc_in,
            })
            .map(Listed::Node)
            .map_err(refuse)
    }
}

/// What a maker or a part written on a node, rather than above it, is
/// told.
///
/// # Arguments
///
/// * `whom`      - The node, for the message.
/// * `node_type` - Its type.
///
/// # Returns
///
/// The message.
fn layer_on_node(whom: &str, node_type: &str) -> String {
    if hardware_kind(node_type).is_some() {
        format!(
            "{whom} has a maker or a part written among its own words: they \
             are the layers its type's nodes are written under, `- \
             manufacturer ti:` and then `- part ina226:`, with the node under \
             them"
        )
    } else {
        format!(
            "{whom} names a maker or a part, and a {node_type} node is not \
             hardware: only hardware has a maker"
        )
    }
}

/// The editor's `tcs-cfge` section.
struct EditorSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for EditorSeed<'_, H> {
    type Value = Option<H::Editor>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Option<H::Editor>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for EditorSeed<'_, H> {
    type Value = Option<H::Editor>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the tcs-cfge section: nodes and set-aside")
    }

    /// The section's key with nothing after it, which is no section.
    fn visit_unit<E: de::Error>(self) -> Result<Option<H::Editor>, E> {
        Ok(None)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Option<H::Editor>, A::Error> {
        let mut nodes = Vec::new();
        let mut set_aside = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            once(&mut seen, &key, "the tcs-cfge section")?;
            let names: &'static [&'static str] = match key.as_str() {
                "nodes" => &["x", "y"],
                "set-aside" => &["concern"],
                _ => {
                    return Err(refuse(format!(
                        "the tcs-cfge section holds nodes and set-aside, and \
                         not {key}"
                    )))
                }
            };
            let what = if key == "nodes" { "nodes" } else { "set-aside" };
            let entries = map.next_value_seed(Entries { what, names })?;
            for (node, mut said) in entries {
                if what == "nodes" {
                    let mut at = |axis: &str| {
                        coordinate(
                            &node,
                            axis,
                            &said.remove(axis).unwrap_or_default(),
                        )
                        .map_err(refuse::<A::Error>)
                    };
                    let x = at("x")?;
                    let y = at("y")?;
                    nodes.push(
                        self.0
                            .placed(PlacedParts { node, x, y })
                            .map_err(refuse)?,
                    );
                } else {
                    let concern = said.remove("concern").unwrap_or_default();
                    set_aside.push(
                        self.0
                            .aside(AsideParts { node, concern })
                            .map_err(refuse)?,
                    );
                }
            }
        }
        self.0
            .editor(EditorParts { nodes, set_aside })
            .map(Some)
            .map_err(refuse)
    }
}

/// The entries of a list in the editor's section, each a mapping naming a
/// node and saying some words about it: `- { node: temp_1, x: 34, y: 34 }`.
pub(crate) struct Entries {
    /// The list's name, for the messages.
    pub(crate) what: &'static str,
    /// The words each entry says beside the node it names, all required.
    pub(crate) names: &'static [&'static str],
}

/// One entry of [`Entries`]: the node it names, and its words by name.
pub(crate) type Entry = (String, std::collections::BTreeMap<String, String>);

impl<'de> DeserializeSeed<'de> for Entries {
    type Value = Vec<Entry>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Vec<Entry>, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Entries {
    type Value = Vec<Entry>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "the entries of {}, each naming a node", self.what)
    }

    fn visit_unit<E: de::Error>(self) -> Result<Vec<Entry>, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Vec<Entry>, A::Error> {
        let mut all: Vec<Entry> = Vec::new();
        while let Some(one) = seq.next_element_seed(EntrySeed {
            what: self.what,
            names: self.names,
        })? {
            let again = all.iter().any(|(name, said)| {
                name == &one.0 && (self.what == "nodes" || said == &one.1)
            });
            if again {
                return Err(refuse(entry_twice(self.what, &one.0)));
            }
            all.push(one);
        }
        Ok(all)
    }
}

/// One entry of a list in the editor's section.
struct EntrySeed {
    /// The list's name, for the messages.
    what: &'static str,
    /// The words it says beside the node.
    names: &'static [&'static str],
}

impl<'de> DeserializeSeed<'de> for EntrySeed {
    type Value = Entry;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Entry, D::Error> {
        d.deserialize_map(self)
    }
}

impl EntrySeed {
    /// Says how an entry is written, for a message.
    ///
    /// # Returns
    ///
    /// `` `- { node: <name>, x: ..., y: ... }` ``.
    fn spelled(&self) -> String {
        format!(
            "`- {{ node: <name>, {} }}`",
            self.names
                .iter()
                .map(|n| format!("{n}: ..."))
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

impl<'de> Visitor<'de> for EntrySeed {
    type Value = Entry;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "an entry of {} naming a node", self.what)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Entry, A::Error> {
        let mut name: Option<String> = None;
        let mut said = std::collections::BTreeMap::new();
        while let Some(key) = map.next_key::<String>()? {
            let value = map
                .next_value_seed(Value { what: &key })?
                .unwrap_or_default()
                .trim()
                .to_string();
            let fresh = if key == "node" {
                name.replace(value).is_none()
            } else if self.names.contains(&key.as_str()) {
                said.insert(key.clone(), value).is_none()
            } else {
                return Err(refuse(format!(
                    "an entry of {} is written {}, and this one says {key}",
                    self.what,
                    self.spelled()
                )));
            };
            if !fresh {
                return Err(refuse(format!(
                    "an entry of {} says {key} twice",
                    self.what
                )));
            }
        }
        let name = name.filter(|n| !n.is_empty()).ok_or_else(|| {
            refuse::<A::Error>(format!(
                "an entry of {} names no node: write it as {}",
                self.what,
                self.spelled()
            ))
        })?;
        if let Some(missing) =
            self.names.iter().find(|n| !said.contains_key(**n))
        {
            return Err(refuse(format!(
                "the entry of {} for \"{name}\" says no {missing}: write it \
                 as {}",
                self.what,
                self.spelled()
            )));
        }
        Ok((name, said))
    }
}
