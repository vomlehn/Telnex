//! Reading a simulator file written in YAML through callbacks shaped to
//! YAML.
//!
//! A simulator file's YAML is a mapping of sections: three of them --
//! `tcspecial`, `tcs-sim` and `gateway` -- mappings of settings; the
//! groups a sequence of mappings, each named by its `group` key; the
//! simulated devices a sequence of entries, each a mapping of one key,
//! `type network`, whose value is the sequence of its devices, each named
//! by its `device` key; the world a mapping of its `ambient_temp` and its
//! `physical`, whose components are grouped by type as the devices are and
//! named by their `component` key, and whose connections are each a `from`
//! and a `to`; and the editor's section the places of the components and the
//! pages they are drawn on. [`parse`] reads that shape and calls a
//! [`Handler`] for each thing, bottom-up; [`Tree`] makes the
//! [`SimConfigFile`] every program reads.
//!
//! A refusal -- the reader's or a handler's -- is reported with the path of
//! keys and the line, as a configuration's is.

use std::collections::BTreeSet;
use std::fmt;

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;

use super::{
    device_type_twice, kind_of, no_devices, not_a_setting, section_twice,
    setting_twice, settings_into, unknown_section, unnamed, Entry, Said,
    Settings, SECTIONS,
};
use crate::graph::handler::coordinate;
use crate::graph::handler::yaml::{
    checked_key, once, refuse, Entries, Prose, Value, Values,
};
use crate::graph::Placed;
use crate::node::chip;
use crate::node::physical::{
    grouped as physical, Component, Connection, PhysicalSection, WorldSection,
};
use crate::sim_config::{
    SimConfigFile, SimDevice, SimGateway, SimGroup, SimTcsCfge, SimTcsSim,
    SimTcspecial,
};
use crate::types::DHType;
use crate::{Scalar, TcsError, TcsResult};

/// What a callback returns: what the handler made of a thing, or why it
/// refuses the file, in words the reader puts the place beside.
pub type Made<T> = Result<T, String>;

/// One callback for each thing a YAML simulator file holds.
///
/// Each associated type is what the handler makes of such a thing, and the
/// callback makes it from the thing's parts: its scalars, and what the
/// handler made of each thing inside it, which were handed to their own
/// callbacks first. A type a handler has no use for can be `()`. A callback
/// that returns an error stops the reading, and [`parse`] returns it, at the
/// place in the file the reader had got to.
pub trait Handler {
    /// What a section of settings is made into.
    type Settings;
    /// What a group of settings is made into.
    type Group;
    /// What a simulated device is made into.
    type Device;
    /// What a simulated device type's entry is made into.
    type DeviceType;
    /// What a physical component is made into.
    type Component;
    /// What a physical component type's entry is made into.
    type ComponentType;
    /// What a connection is made into.
    type Connection;
    /// What the world is made into.
    type World;
    /// What a component's place in the editor is made into.
    type Placed;
    /// What a page of the editor is made into.
    type Page;
    /// What the editor's section is made into.
    type Editor;
    /// What the file is made into.
    type File;

    /// Makes something of a section of settings: `tcspecial`, `tcs-sim` or
    /// `gateway`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Which section, and its settings.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn settings(&mut self, parts: SettingsParts) -> Made<Self::Settings>;

    /// Makes something of a group of settings.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its name and settings.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn group(&mut self, parts: GroupParts) -> Made<Self::Group>;

    /// Makes something of a simulated device.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its type, name and settings.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn device(&mut self, parts: DeviceParts) -> Made<Self::Device>;

    /// Makes something of a simulated device type's entry.
    ///
    /// # Arguments
    ///
    /// * `parts` - The type and what was made of its devices.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn device_type(
        &mut self,
        parts: DeviceTypeParts<Self>,
    ) -> Made<Self::DeviceType>;

    /// Makes something of a physical component.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its type, name and settings.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn component(&mut self, parts: ComponentParts) -> Made<Self::Component>;

    /// Makes something of a physical component type's entry.
    ///
    /// # Arguments
    ///
    /// * `parts` - The type and what was made of its components.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn component_type(
        &mut self,
        parts: ComponentTypeParts<Self>,
    ) -> Made<Self::ComponentType>;

    /// Makes something of a connection.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its two ends.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn connection(&mut self, parts: ConnectionParts) -> Made<Self::Connection>;

    /// Makes something of the world.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its ambient temperature, and what was made of its
    ///             components' types and its connections.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn world(&mut self, parts: WorldParts<Self>) -> Made<Self::World>;

    /// Makes something of a component's place in the editor.
    ///
    /// # Arguments
    ///
    /// * `parts` - The component and where it was drawn.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn placed(&mut self, parts: PlacedParts) -> Made<Self::Placed>;

    /// Makes something of a page of the editor.
    ///
    /// # Arguments
    ///
    /// * `parts` - The subdiagram and the components drawn on its page.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn page(&mut self, parts: PageParts) -> Made<Self::Page>;

    /// Makes something of the editor's section.
    ///
    /// # Arguments
    ///
    /// * `parts` - What was made of its places and its pages.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn editor(&mut self, parts: EditorParts<Self>) -> Made<Self::Editor>;

    /// Makes something of the file.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its description, and what was made of each section.
    ///
    /// # Returns
    ///
    /// What the handler makes of it, which [`parse`] returns.
    ///
    /// # Errors
    ///
    /// The handler's refusal.
    fn file(&mut self, parts: FileParts<Self>) -> Made<Self::File>;
}

/// A section that is a mapping of settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsParts {
    /// Which section.
    pub section: Settings,
    /// Each setting and its scalar, in the order written, each once.
    pub settings: Vec<(String, Scalar)>,
}

/// An entry of `simulated_device_groups`: `- group: zone_temps` and its
/// settings.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupParts {
    /// The scalar under `group`.
    pub name: String,
    /// Every other key and its scalar, in the order written, each once.
    pub settings: Vec<(String, Scalar)>,
}

/// A simulated device: `- device: temp_1` and its settings, under its
/// type's entry.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceParts {
    /// Its type, from the key of the entry it is written under.
    pub device_type: String,
    /// The maker and part it is written under, for a hardware device.
    pub part: Option<crate::graph::PartOf>,
    /// The scalar under `device`.
    pub name: String,
    /// Every other key and its scalar, in the order written, each once:
    /// its settings, its `group` and its `configuration`.
    pub settings: Vec<(String, Scalar)>,
}

/// An entry of `simulated_devices`: `type network` and its devices.
pub struct DeviceTypeParts<H: Handler + ?Sized> {
    /// The key, as written: `type network`.
    pub key: String,
    /// The type it names: `network`.
    pub device_type: String,
    /// What was made of each device, in the order written.
    pub devices: Vec<H::Device>,
}

/// A physical component: `- component: zone` and its settings, under its
/// type's entry.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentParts {
    /// Its type, from the key of the entry it is written under.
    pub component_type: String,
    /// The scalar under `component`.
    pub name: String,
    /// Every other key and its scalar, in the order written, each once.
    pub settings: Vec<(String, Scalar)>,
}

/// An entry of the physical model's `components`: `type heater` and its
/// components.
pub struct ComponentTypeParts<H: Handler + ?Sized> {
    /// The key, as written: `type heater`.
    pub key: String,
    /// The type it names: `heater`.
    pub component_type: String,
    /// What was made of each component, in the order written.
    pub components: Vec<H::Component>,
}

/// An entry of the physical model's `connections`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionParts {
    /// The `from` scalar: an output, `heater_1.heat`.
    pub from: String,
    /// The `to` scalar: an input, `zone.heat`.
    pub to: String,
}

/// The `world` section.
pub struct WorldParts<H: Handler + ?Sized> {
    /// The `ambient_temp` scalar, where it is written.
    pub ambient_temp: Option<String>,
    /// What was made of each entry of `physical`'s `components`.
    pub components: Vec<H::ComponentType>,
    /// What was made of each entry of `physical`'s `connections`.
    pub connections: Vec<H::Connection>,
}

/// An entry of the editor's `nodes`: `- { node: zone, x: -94, y: 185 }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedParts {
    /// The component.
    pub node: String,
    /// The `x` scalar, read.
    pub x: i32,
    /// The `y` scalar, read.
    pub y: i32,
}

/// An entry of the editor's `pages`: `thermostat-common: [zone]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageParts {
    /// The key: the subdiagram whose page it is.
    pub subdiagram: String,
    /// The components drawn on it, in the order written.
    pub components: Vec<String>,
}

/// The `tcs-cfge` section.
pub struct EditorParts<H: Handler + ?Sized> {
    /// What was made of each entry of `nodes`.
    pub nodes: Vec<H::Placed>,
    /// What was made of each entry of `pages`.
    pub pages: Vec<H::Page>,
}

/// The file: a mapping of sections.
pub struct FileParts<H: Handler + ?Sized> {
    /// The `description` scalar, trimmed.
    pub description: Option<String>,
    /// What was made of `tcspecial`, where the file has it.
    pub tcspecial: Option<H::Settings>,
    /// What was made of `tcs-sim`, where the file has it.
    pub tcs_sim: Option<H::Settings>,
    /// What was made of `gateway`, where the file has it.
    pub gateway: Option<H::Settings>,
    /// What was made of `world`, where the file has it.
    pub world: Option<H::World>,
    /// What was made of each group.
    pub groups: Vec<H::Group>,
    /// What was made of each entry of `simulated_devices`.
    pub devices: Vec<H::DeviceType>,
    /// What was made of `tcs-cfge`, where the file has it.
    pub editor: Option<H::Editor>,
}

/// Reads a YAML simulator file through a handler.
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
/// not YAML, a file not in a simulator file's shape, and a handler's
/// refusal.
pub fn parse<H: Handler>(text: &str, handler: &mut H) -> TcsResult<H::File> {
    FileSeed(handler)
        .deserialize(serde_norway::Deserializer::from_str(text))
        .map_err(TcsError::from)
}

/// Reads a world section's text through a handler, as it would stand
/// alone: `ambient_temp:` and `physical:` at the left margin. The same
/// reading as a whole file's `world:`, its lines and columns its own.
///
/// # Arguments
///
/// * `text`    - The section's value.
/// * `handler` - What is called for each thing the section holds.
///
/// # Returns
///
/// What the handler made of the world, or `None` for empty text.
///
/// # Errors
///
/// [`TcsError::Yaml`], with the path of keys and the line, for text that is
/// not YAML, a world not in its shape, and a handler's refusal.
pub(crate) fn parse_world<H: Handler>(
    text: &str,
    handler: &mut H,
) -> TcsResult<Option<H::World>> {
    WorldSeed(handler)
        .deserialize(serde_norway::Deserializer::from_str(text))
        .map_err(TcsError::from)
}

/// The handler that makes the tree every program reads: a
/// [`SimConfigFile`], each list held in name order, as the order a file
/// writes its entries in means nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tree;

/// What the tree makes of a section of settings.
#[derive(Debug, Clone)]
pub enum MadeSettings {
    /// The `tcspecial` section.
    Tcspecial(SimTcspecial),
    /// The `tcs-sim` section.
    TcsSim(SimTcsSim),
    /// The `gateway` section.
    Gateway(SimGateway),
}

/// Makes a section of settings, as the tree does in either language.
///
/// # Arguments
///
/// * `section`  - Which.
/// * `settings` - Its settings.
///
/// # Returns
///
/// The section, read.
///
/// # Errors
///
/// What the section's reader refuses.
pub(crate) fn settings_made(
    section: Settings,
    settings: Vec<(String, Scalar)>,
) -> Made<MadeSettings> {
    Ok(match section {
        Settings::Tcspecial => {
            MadeSettings::Tcspecial(settings_into(settings)?)
        }
        Settings::TcsSim => MadeSettings::TcsSim(settings_into(settings)?),
        Settings::Gateway => MadeSettings::Gateway(settings_into(settings)?),
    })
}

/// Makes a group, as the tree does in either language.
///
/// # Arguments
///
/// * `name`     - Its name.
/// * `settings` - Its settings.
///
/// # Returns
///
/// The group.
///
/// # Errors
///
/// What a group's reader refuses.
pub(crate) fn group_made(
    name: String,
    mut settings: Vec<(String, Scalar)>,
) -> Made<SimGroup> {
    settings.push(("name".to_string(), Scalar::of(name)));
    settings_into(settings)
}

/// Makes a simulated device, as the tree does in either language.
///
/// # Arguments
///
/// * `device_type` - Its type.
/// * `part`        - The maker and part it is under, for hardware.
/// * `name`        - Its name.
/// * `settings`    - Its settings.
///
/// # Returns
///
/// The device, its type and part set.
///
/// # Errors
///
/// What a device's reader refuses.
pub(crate) fn device_made(
    device_type: String,
    part: Option<crate::graph::PartOf>,
    name: String,
    mut settings: Vec<(String, Scalar)>,
) -> Made<SimDevice> {
    settings.push(("name".to_string(), Scalar::of(name)));
    let mut device: SimDevice = settings_into(settings)?;
    device.settings.dh_type = Some(device_type);
    device.settings.part = part;
    Ok(device)
}

/// Makes the file, as the tree does in either language.
///
/// # Arguments
///
/// * `description` - Its description.
/// * `sections`    - What was made of each section of settings.
/// * `world`       - Its world.
/// * `groups`      - Its groups.
/// * `devices`     - Each type's devices.
/// * `editor`      - The editor's section.
///
/// # Returns
///
/// The file, its groups and devices in name order.
pub(crate) fn file_made(
    description: Option<String>,
    sections: impl IntoIterator<Item = MadeSettings>,
    world: Option<WorldSection>,
    mut groups: Vec<SimGroup>,
    devices: Vec<Vec<SimDevice>>,
    editor: Option<SimTcsCfge>,
) -> SimConfigFile {
    let (mut tcspecial, mut tcs_sim, mut gateway) = (None, None, None);
    for section in sections {
        match section {
            MadeSettings::Tcspecial(s) => tcspecial = Some(s),
            MadeSettings::TcsSim(s) => tcs_sim = Some(s),
            MadeSettings::Gateway(s) => gateway = Some(s),
        }
    }
    groups.sort_by(|a, b| a.name.cmp(&b.name));
    let mut devices: Vec<SimDevice> = devices.into_iter().flatten().collect();
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    SimConfigFile {
        description,
        tcspecial,
        tcs_sim,
        gateway,
        simulated_device_groups: groups,
        world,
        simulated_devices: devices,
        tcs_cfge: editor,
    }
}

impl Handler for Tree {
    type Settings = MadeSettings;
    type Group = SimGroup;
    type Device = SimDevice;
    type DeviceType = Vec<SimDevice>;
    type Component = Component;
    type ComponentType = Vec<Component>;
    type Connection = Connection;
    type World = WorldSection;
    type Placed = Placed;
    type Page = (String, Vec<String>);
    type Editor = SimTcsCfge;
    type File = SimConfigFile;

    /// Reads the section with its own reader.
    fn settings(&mut self, parts: SettingsParts) -> Made<MadeSettings> {
        settings_made(parts.section, parts.settings)
    }

    /// Reads the group with a group's reader.
    fn group(&mut self, parts: GroupParts) -> Made<SimGroup> {
        group_made(parts.name, parts.settings)
    }

    /// Reads the device with a device's reader.
    fn device(&mut self, parts: DeviceParts) -> Made<SimDevice> {
        device_made(parts.device_type, parts.part, parts.name, parts.settings)
    }

    /// Gives the type's devices.
    fn device_type(
        &mut self,
        parts: DeviceTypeParts<Self>,
    ) -> Made<Vec<SimDevice>> {
        Ok(parts.devices)
    }

    /// Reads the component with its type's reader.
    fn component(&mut self, parts: ComponentParts) -> Made<Component> {
        let mut settings = parts.settings;
        settings.push(("component".to_string(), Scalar::of(parts.name)));
        physical::component_of(&parts.component_type, settings)
    }

    /// Gives the type's components.
    fn component_type(
        &mut self,
        parts: ComponentTypeParts<Self>,
    ) -> Made<Vec<Component>> {
        Ok(parts.components)
    }

    /// Makes the connection.
    fn connection(&mut self, parts: ConnectionParts) -> Made<Connection> {
        Ok(Connection {
            from: parts.from,
            to: parts.to,
        })
    }

    /// Makes the world, its components in name order, which is the order
    /// it is made and run in.
    fn world(&mut self, parts: WorldParts<Self>) -> Made<WorldSection> {
        let mut components: Vec<Component> =
            parts.components.into_iter().flatten().collect();
        components.sort_by(|a, b| a.name().cmp(b.name()));
        Ok(WorldSection {
            ambient_temp: parts.ambient_temp.filter(|t| !t.is_empty()),
            physical: PhysicalSection {
                components,
                connections: parts.connections,
            },
        })
    }

    /// Makes the component's place.
    fn placed(&mut self, parts: PlacedParts) -> Made<Placed> {
        Ok(crate::graph::handler::placed(parts.node, parts.x, parts.y))
    }

    /// Makes the page.
    fn page(&mut self, parts: PageParts) -> Made<(String, Vec<String>)> {
        Ok((parts.subdiagram, parts.components))
    }

    /// Makes the editor's section.
    fn editor(&mut self, parts: EditorParts<Self>) -> Made<SimTcsCfge> {
        Ok(SimTcsCfge {
            nodes: parts.nodes,
            pages: parts.pages.into_iter().collect(),
        })
    }

    /// Makes the file.
    fn file(&mut self, parts: FileParts<Self>) -> Made<SimConfigFile> {
        Ok(file_made(
            parts.description,
            [parts.tcspecial, parts.tcs_sim, parts.gateway]
                .into_iter()
                .flatten(),
            parts.world,
            parts.groups,
            parts.devices,
            parts.editor,
        ))
    }
}

impl<H: Handler + ?Sized> DeviceTypeParts<H> {
    /// Gives the same parts as another handler's, one that makes a simulated
    /// device type's devices as this one does: so a handler can hand its
    /// parts on to another, as [`Observing`] hands them to [`Tree`].
    ///
    /// # Returns
    ///
    /// The parts, unchanged.
    pub fn retyped<G: Handler<Device = H::Device> + ?Sized>(
        self,
    ) -> DeviceTypeParts<G> {
        DeviceTypeParts {
            key: self.key,
            device_type: self.device_type,
            devices: self.devices,
        }
    }
}

impl<H: Handler + ?Sized> ComponentTypeParts<H> {
    /// Gives the same parts as another handler's, one that makes a physical
    /// component type's components as this one does: so a handler can hand its
    /// parts on to another, as [`Observing`] hands them to [`Tree`].
    ///
    /// # Returns
    ///
    /// The parts, unchanged.
    pub fn retyped<G: Handler<Component = H::Component> + ?Sized>(
        self,
    ) -> ComponentTypeParts<G> {
        ComponentTypeParts {
            key: self.key,
            component_type: self.component_type,
            components: self.components,
        }
    }
}

impl<H: Handler + ?Sized> WorldParts<H> {
    /// Gives the same parts as another handler's, one that makes the world as
    /// this one does: so a handler can hand its parts on to another, as
    /// [`Observing`] hands them to [`Tree`].
    ///
    /// # Returns
    ///
    /// The parts, unchanged.
    pub fn retyped<
        G: Handler<
                ComponentType = H::ComponentType,
                Connection = H::Connection,
            > + ?Sized,
    >(
        self,
    ) -> WorldParts<G> {
        WorldParts {
            ambient_temp: self.ambient_temp,
            components: self.components,
            connections: self.connections,
        }
    }
}

impl<H: Handler + ?Sized> EditorParts<H> {
    /// Gives the same parts as another handler's, one that makes the editor's
    /// section as this one does: so a handler can hand its parts on to another,
    /// as [`Observing`] hands them to [`Tree`].
    ///
    /// # Returns
    ///
    /// The parts, unchanged.
    pub fn retyped<G: Handler<Placed = H::Placed, Page = H::Page> + ?Sized>(
        self,
    ) -> EditorParts<G> {
        EditorParts {
            nodes: self.nodes,
            pages: self.pages,
        }
    }
}

impl<H: Handler + ?Sized> FileParts<H> {
    /// Gives the same parts as another handler's, one that makes the whole file
    /// as this one does: so a handler can hand its parts on to another, as
    /// [`Observing`] hands them to [`Tree`].
    ///
    /// # Returns
    ///
    /// The parts, unchanged.
    pub fn retyped<
        G: Handler<
                Settings = H::Settings,
                World = H::World,
                Group = H::Group,
                DeviceType = H::DeviceType,
                Editor = H::Editor,
            > + ?Sized,
    >(
        self,
    ) -> FileParts<G> {
        FileParts {
            description: self.description,
            tcspecial: self.tcspecial,
            tcs_sim: self.tcs_sim,
            gateway: self.gateway,
            world: self.world,
            groups: self.groups,
            devices: self.devices,
            editor: self.editor,
        }
    }
}

/// Callbacks that see each thing as [`Tree`] makes it, inner things before the
/// things that hold them. Each does nothing unless overridden, so an observer
/// implements only those it needs; [`Observing`] reads with one.
pub trait Observer {
    /// Sees a section of settings, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn settings(&mut self, v: &MadeSettings) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a group of settings, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn group(&mut self, v: &SimGroup) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a simulated device, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn device(&mut self, v: &SimDevice) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a simulated device type's devices, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn device_type(&mut self, v: &Vec<SimDevice>) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a physical component, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn component(&mut self, v: &Component) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a physical component type's components, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn component_type(&mut self, v: &Vec<Component>) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a connection, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn connection(&mut self, v: &Connection) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees the world, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn world(&mut self, v: &WorldSection) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a component's place in the editor, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn placed(&mut self, v: &Placed) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees a page of the editor, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn page(&mut self, v: &(String, Vec<String>)) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees the editor's section, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn editor(&mut self, v: &SimTcsCfge) -> Made<()> {
        let _ = v;
        Ok(())
    }

    /// Sees the whole file, just made.
    ///
    /// # Arguments
    ///
    /// * `v` - What was made.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn file(&mut self, v: &SimConfigFile) -> Made<()> {
        let _ = v;
        Ok(())
    }
}

/// The handler that makes the tree, as [`Tree`] does, and shows each thing to
/// an [`Observer`] as it is made.
#[derive(Debug, Clone, Default)]
pub struct Observing<O: Observer>(
    /// The observer.
    pub O,
);

impl<O: Observer> Handler for Observing<O> {
    type Settings = MadeSettings;
    type Group = SimGroup;
    type Device = SimDevice;
    type DeviceType = Vec<SimDevice>;
    type Component = Component;
    type ComponentType = Vec<Component>;
    type Connection = Connection;
    type World = WorldSection;
    type Placed = Placed;
    type Page = (String, Vec<String>);
    type Editor = SimTcsCfge;
    type File = SimConfigFile;

    /// Makes a section of settings as [`Tree`] does, and shows it to the
    /// observer.
    fn settings(&mut self, parts: SettingsParts) -> Made<MadeSettings> {
        let v = Tree.settings(parts)?;
        self.0.settings(&v)?;
        Ok(v)
    }

    /// Makes a group of settings as [`Tree`] does, and shows it to the
    /// observer.
    fn group(&mut self, parts: GroupParts) -> Made<SimGroup> {
        let v = Tree.group(parts)?;
        self.0.group(&v)?;
        Ok(v)
    }

    /// Makes a simulated device as [`Tree`] does, and shows it to the
    /// observer.
    fn device(&mut self, parts: DeviceParts) -> Made<SimDevice> {
        let v = Tree.device(parts)?;
        self.0.device(&v)?;
        Ok(v)
    }

    /// Makes a simulated device type's devices as [`Tree`] does, and shows it
    /// to the observer.
    fn device_type(
        &mut self,
        parts: DeviceTypeParts<Self>,
    ) -> Made<Vec<SimDevice>> {
        let v = Tree.device_type(parts.retyped())?;
        self.0.device_type(&v)?;
        Ok(v)
    }

    /// Makes a physical component as [`Tree`] does, and shows it to the
    /// observer.
    fn component(&mut self, parts: ComponentParts) -> Made<Component> {
        let v = Tree.component(parts)?;
        self.0.component(&v)?;
        Ok(v)
    }

    /// Makes a physical component type's components as [`Tree`] does, and shows
    /// it to the observer.
    fn component_type(
        &mut self,
        parts: ComponentTypeParts<Self>,
    ) -> Made<Vec<Component>> {
        let v = Tree.component_type(parts.retyped())?;
        self.0.component_type(&v)?;
        Ok(v)
    }

    /// Makes a connection as [`Tree`] does, and shows it to the observer.
    fn connection(&mut self, parts: ConnectionParts) -> Made<Connection> {
        let v = Tree.connection(parts)?;
        self.0.connection(&v)?;
        Ok(v)
    }

    /// Makes the world as [`Tree`] does, and shows it to the observer.
    fn world(&mut self, parts: WorldParts<Self>) -> Made<WorldSection> {
        let v = Tree.world(parts.retyped())?;
        self.0.world(&v)?;
        Ok(v)
    }

    /// Makes a component's place in the editor as [`Tree`] does, and shows it
    /// to the observer.
    fn placed(&mut self, parts: PlacedParts) -> Made<Placed> {
        let v = Tree.placed(parts)?;
        self.0.placed(&v)?;
        Ok(v)
    }

    /// Makes a page of the editor as [`Tree`] does, and shows it to the
    /// observer.
    fn page(&mut self, parts: PageParts) -> Made<(String, Vec<String>)> {
        let v = Tree.page(parts)?;
        self.0.page(&v)?;
        Ok(v)
    }

    /// Makes the editor's section as [`Tree`] does, and shows it to the
    /// observer.
    fn editor(&mut self, parts: EditorParts<Self>) -> Made<SimTcsCfge> {
        let v = Tree.editor(parts.retyped())?;
        self.0.editor(&v)?;
        Ok(v)
    }

    /// Makes the whole file as [`Tree`] does, and shows it to the observer.
    fn file(&mut self, parts: FileParts<Self>) -> Made<SimConfigFile> {
        let v = Tree.file(parts.retyped())?;
        self.0.file(&v)?;
        Ok(v)
    }
}

// ---- The reader -------------------------------------------------------------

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

/// A file with no sections.
///
/// # Returns
///
/// Its parts.
fn no_sections<H: Handler>() -> FileParts<H> {
    FileParts {
        description: None,
        tcspecial: None,
        tcs_sim: None,
        gateway: None,
        world: None,
        groups: Vec::new(),
        devices: Vec::new(),
        editor: None,
    }
}

impl<'de, H: Handler> Visitor<'de> for FileSeed<'_, H> {
    type Value = H::File;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a simulator file: a mapping of its sections")
    }

    /// A file with nothing in it, which says nothing.
    fn visit_none<E: de::Error>(self) -> Result<H::File, E> {
        self.visit_unit()
    }

    /// The same, where the parser offers it as a unit.
    fn visit_unit<E: de::Error>(self) -> Result<H::File, E> {
        self.0.file(no_sections()).map_err(refuse)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<H::File, A::Error> {
        let h = self.0;
        let mut parts = no_sections::<H>();
        let mut seen = BTreeSet::new();
        while let Some(key) = checked_key(&mut map, |key| {
            if !SECTIONS.contains(&key) {
                return Err(unknown_section(key, false));
            }
            if !seen.insert(key.to_string()) {
                return Err(section_twice(key));
            }
            Ok(())
        })? {
            if let Some(section) = Settings::of(&key) {
                let made = map.next_value_seed(SettingsSeed {
                    h: &mut *h,
                    section,
                })?;
                match section {
                    Settings::Tcspecial => parts.tcspecial = made,
                    Settings::TcsSim => parts.tcs_sim = made,
                    Settings::Gateway => parts.gateway = made,
                }
                continue;
            }
            match key.as_str() {
                "description" => {
                    parts.description = map.next_value_seed(Prose {
                        what: "the description",
                    })?;
                }
                "world" => {
                    parts.world = map.next_value_seed(WorldSeed(&mut *h))?;
                }
                "simulated_device_groups" => {
                    parts.groups = map.next_value_seed(GroupsSeed(&mut *h))?;
                }
                "simulated_devices" => {
                    parts.devices =
                        map.next_value_seed(DevicesSeed(&mut *h))?;
                }
                _ => {
                    parts.editor = map.next_value_seed(EditorSeed(&mut *h))?;
                }
            }
        }
        h.file(parts).map_err(refuse)
    }
}

/// Reads a mapping of scalars, each key once.
///
/// # Arguments
///
/// * `map` - The mapping.
/// * `who` - What it is, for the messages: "the tcs-sim section".
///
/// # Returns
///
/// Each key and its scalar, in the order written; a key with nothing after
/// it is an empty scalar, which a setting's reader takes as unstated.
///
/// # Errors
///
/// A key said twice, and a value that is a mapping or a sequence.
fn scalars<'de, A: MapAccess<'de>>(
    map: &mut A,
    who: &str,
) -> Result<Vec<(String, Scalar)>, A::Error> {
    let mut seen = BTreeSet::new();
    let mut all = Vec::new();
    while let Some(key) = map.next_key::<String>()? {
        if !seen.insert(key.clone()) {
            return Err(refuse(setting_twice(who, &key)));
        }
        let what = format!("the {key} of {who}");
        let value = map.next_value_seed(Value { what: &what })?;
        all.push((key, Scalar::of(value.unwrap_or_default())));
    }
    Ok(all)
}

/// A section of settings.
struct SettingsSeed<'h, H> {
    /// The handler.
    h: &'h mut H,
    /// Which section.
    section: Settings,
}

impl<'de, H: Handler> DeserializeSeed<'de> for SettingsSeed<'_, H> {
    type Value = Option<H::Settings>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for SettingsSeed<'_, H> {
    type Value = Option<H::Settings>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "the {} section: a mapping of settings",
            self.section.name()
        )
    }

    /// The section's key with nothing after it, which is no section.
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let who = format!("the {} section", self.section.name());
        let settings = scalars(&mut map, &who)?;
        self.h
            .settings(SettingsParts {
                section: self.section,
                settings,
            })
            .map(Some)
            .map_err(refuse)
    }
}

/// Reads an entry of the devices or the groups: its name and its settings.
///
/// # Arguments
///
/// * `map`   - The entry's mapping.
/// * `entry` - Which kind of entry.
/// * `kind`  - A device's type; `None` for a group.
///
/// # Returns
///
/// Its name and its settings.
///
/// # Errors
///
/// No name, a word that may not be a setting, a key said twice, and a
/// value that is not a scalar.
fn entry_of<'de, A: MapAccess<'de>>(
    map: &mut A,
    entry: Entry,
    kind: Option<&str>,
) -> Result<(String, Said), A::Error> {
    let mut name: Option<String> = None;
    let mut seen = BTreeSet::new();
    let mut settings = Vec::new();
    while let Some(key) = map.next_key::<String>()? {
        if key == entry.word() {
            once(&mut seen, &key, &format!("a {}", entry.what()))?;
            let what = format!("the {key} of a {}", entry.what());
            name = map.next_value_seed(Value { what: &what })?;
            continue;
        }
        if let Some(why) = not_a_setting(entry, &key, false) {
            return Err(refuse(why));
        }
        let who = name
            .clone()
            .unwrap_or_else(|| format!("a {}", entry.what()));
        once(&mut seen, &key, &who)?;
        let what = format!("the {key} of {who}");
        // A chip's connects may be a mapping, a terminal for each thing it
        // measures: see `crate::sim_config::measured_text`.
        if key == "connects" {
            let value = map.next_value_seed(Mapped {
                what: &what,
                expected: "a terminal, such as zone.temperature, or a \
                           mapping of a terminal for each measurement",
                join: crate::sim_config::measured_text,
                scalar_too: true,
            })?;
            settings.push((key, Scalar::of(value)));
            continue;
        }
        let value = map.next_value_seed(Value { what: &what })?;
        settings.push((key, Scalar::of(value.unwrap_or_default())));
    }
    let name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| refuse::<A::Error>(unnamed(entry, kind, false)))?;
    Ok((name, settings))
}

/// Writes a mapping, as its pairs of key and value, as one line, or says
/// what is wrong with it.
type Join = fn(&[(String, String)]) -> Result<String, String>;

/// A setting that may be written as a mapping, which is kept as one line
/// of text, as its own function writes it: a `connects`, a terminal,
/// terminals separated by commas, or a mapping of a terminal for each thing
/// a chip measures; or a selector switch's `positions`, a mapping of each
/// position's name to its off value.
struct Mapped<'a> {
    /// What it is, for the messages.
    what: &'a str,
    /// What it should be, for the messages.
    expected: &'a str,
    /// Writes a mapping as its line, or says what is wrong with it.
    join: Join,
    /// Whether it may be written as a single value too, as a `connects`
    /// may; a selector's `positions` may not.
    scalar_too: bool,
}

impl Mapped<'_> {
    /// Takes a single value, where one may be written, as written.
    ///
    /// # Arguments
    ///
    /// * `said` - The value, as text.
    ///
    /// # Returns
    ///
    /// It.
    ///
    /// # Errors
    ///
    /// Where only a mapping may be written: saying what was expected.
    fn scalar<E: de::Error>(&self, said: String) -> Result<String, E> {
        if self.scalar_too {
            Ok(said)
        } else {
            Err(E::custom(format!(
                "{} is \"{said}\", and should be {}",
                self.what, self.expected
            )))
        }
    }
}

impl<'de> DeserializeSeed<'de> for Mapped<'_> {
    type Value = String;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<String, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Mapped<'_> {
    type Value = String;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}: {}", self.what, self.expected)
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
        self.scalar(v.to_string())
    }

    /// A number or a boolean, kept as written, so that what reads the
    /// terminal can say why it is not one.
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<String, E> {
        self.scalar(v.to_string())
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<String, E> {
        self.scalar(v.to_string())
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<String, E> {
        self.scalar(v.to_string())
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<String, E> {
        self.scalar(v.to_string())
    }

    fn visit_unit<E: de::Error>(self) -> Result<String, E> {
        self.scalar(String::new())
    }

    fn visit_none<E: de::Error>(self) -> Result<String, E> {
        self.scalar(String::new())
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<String, A::Error> {
        let mut pairs = Vec::new();
        while let Some(measured) = map.next_key::<String>()? {
            let what = format!("{}'s {measured}", self.what);
            let terminal = map
                .next_value_seed(Value { what: &what })?
                .unwrap_or_default();
            pairs.push((measured, terminal));
        }
        (self.join)(&pairs).map_err(refuse)
    }
}

/// `simulated_device_groups`: a sequence of groups.
struct GroupsSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for GroupsSeed<'_, H> {
    type Value = Vec<H::Group>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for GroupsSeed<'_, H> {
    type Value = Vec<H::Group>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "the groups of settings, each named by group")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        if v.trim().is_empty() {
            return Ok(Vec::new());
        }
        Err(refuse(format!(
            "simulated_device_groups holds groups, not \"{v}\""
        )))
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut groups = Vec::new();
        while let Some(group) =
            seq.next_element_seed(GroupSeed(&mut *self.0))?
        {
            groups.push(group);
        }
        Ok(groups)
    }
}

/// One group.
struct GroupSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for GroupSeed<'_, H> {
    type Value = H::Group;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for GroupSeed<'_, H> {
    type Value = H::Group;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "a group, written {}", Entry::Group.spelled(false))
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let (name, settings) = entry_of(&mut map, Entry::Group, None)?;
        self.0.group(GroupParts { name, settings }).map_err(refuse)
    }
}

/// `simulated_devices`: a sequence of type entries.
struct DevicesSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for DevicesSeed<'_, H> {
    type Value = Vec<H::DeviceType>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for DevicesSeed<'_, H> {
    type Value = Vec<H::DeviceType>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "the simulated devices, grouped by type")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        if v.trim().is_empty() {
            return Ok(Vec::new());
        }
        Err(refuse(format!(
            "simulated_devices holds types and their devices, not \"{v}\""
        )))
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut types: Vec<String> = Vec::new();
        let mut all = Vec::new();
        while let Some(made) = seq.next_element_seed(DeviceTypeSeed {
            h: &mut *self.0,
            types: &mut types,
        })? {
            all.push(made);
        }
        Ok(all)
    }
}

/// An entry of `simulated_devices`: `type network:` and its devices.
struct DeviceTypeSeed<'h, 't, H> {
    /// The handler.
    h: &'h mut H,
    /// The types read so far, to refuse one written twice.
    types: &'t mut Vec<String>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for DeviceTypeSeed<'_, '_, H> {
    type Value = H::DeviceType;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for DeviceTypeSeed<'_, '_, H> {
    type Value = H::DeviceType;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "an entry of simulated_devices naming a type, as `type \
             network:`, with its devices under it"
        )
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let Some(key) = map.next_key::<String>()? else {
            return Err(refuse(
                "an entry of simulated_devices is empty: it names a type, as \
                 `- type network:`, with its devices under it",
            ));
        };
        let Some(named) = key.strip_prefix("type ") else {
            return Err(refuse(format!(
                "\"{key}\" is not a type: each entry of simulated_devices is \
                 the word type, a space and the kind of the devices under \
                 it, as `- type network:`"
            )));
        };
        kind_of(named).map_err(refuse)?;
        let named = named.to_string();
        if self.types.contains(&named) {
            return Err(refuse(device_type_twice(&named, false)));
        }
        self.types.push(named.clone());
        let devices = map.next_value_seed(DeviceList {
            h: &mut *self.h,
            kind: &named,
        })?;
        if let Some(more) = map.next_key::<String>()? {
            return Err(refuse(format!(
                "the entry for type {named} says {more} as well: an entry of \
                 simulated_devices names one type, and its devices are the \
                 list under it"
            )));
        }
        if devices.is_empty() {
            return Err(refuse(no_devices(&named, false)));
        }
        self.h
            .device_type(DeviceTypeParts {
                key,
                device_type: named,
                devices,
            })
            .map_err(refuse)
    }
}

/// The devices of one type.
struct DeviceList<'h, 'k, H> {
    /// The handler.
    h: &'h mut H,
    /// Their type.
    kind: &'k str,
}

impl<'de, H: Handler> DeserializeSeed<'de> for DeviceList<'_, '_, H> {
    type Value = Vec<H::Device>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for DeviceList<'_, '_, H> {
    type Value = Vec<H::Device>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "the list of {} devices, each `- device: <name>`",
            self.kind
        )
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut devices = Vec::new();
        // A hardware type's devices are under its makers and parts, as its
        // nodes are in the configuration.
        if let Some(kind) =
            DHType::from_spelling(self.kind).filter(|kind| kind.is_hardware())
        {
            let mut makers = BTreeSet::new();
            while let Some(()) = seq.next_element_seed(SimMakerSeed {
                h: &mut *self.h,
                kind_word: self.kind,
                kind,
                makers: &mut makers,
                all: &mut devices,
            })? {}
            return Ok(devices);
        }
        while let Some(device) = seq.next_element_seed(DeviceSeed {
            h: &mut *self.h,
            kind: self.kind,
            part: None,
        })? {
            devices.push(device);
        }
        Ok(devices)
    }
}

/// Reads the name a maker's or a part's key gives, as `manufacturer ti`.
///
/// # Arguments
///
/// * `word` - `manufacturer` or `part`.
/// * `key`  - The key.
///
/// # Returns
///
/// The name, or `None` where the key is not the word and a space.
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

/// One maker of a hardware type's simulated devices: `- manufacturer ti:`.
struct SimMakerSeed<'h, 'm, H: Handler> {
    /// The handler.
    h: &'h mut H,
    /// The type, as written.
    kind_word: &'m str,
    /// Its kind.
    kind: DHType,
    /// The type's makers so far, to refuse one written twice.
    makers: &'m mut BTreeSet<String>,
    /// The type's devices so far, which this maker's join.
    all: &'m mut Vec<H::Device>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for SimMakerSeed<'_, '_, H> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for SimMakerSeed<'_, '_, H> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "a maker of {} parts, as `- manufacturer ti:`, with its parts \
             under it",
            self.kind_word
        )
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let kind_word = self.kind_word;
        let Some(key) = map.next_key::<String>()? else {
            return Err(refuse(format!(
                "an entry of type {kind_word} is empty: a hardware device is \
                 written under its maker and part, as in the configuration"
            )));
        };
        let maker = match layer_in_key("manufacturer", &key) {
            Some(named) => named.map_err(refuse)?.to_string(),
            None if key == "device" => {
                return Err(refuse(format!(
                    "{} {kind_word} device is hardware, and is written \
                     under the maker and part its node is under in the \
                     configuration: `- manufacturer ti:`, then `- part \
                     ina226:`, then the device",
                    self.kind.article()
                )))
            }
            None => {
                return Err(refuse(format!(
                    "\"{key}\" is not a maker: each entry of a hardware type \
                     is the word manufacturer, a space and the maker's name, \
                     as `- manufacturer ti:`"
                )))
            }
        };
        if let Some(why) = chip::maker_refused(&maker) {
            return Err(refuse(why));
        }
        if !self.makers.insert(maker.clone()) {
            return Err(refuse(format!(
                "manufacturer {maker} is written twice under type \
                 {kind_word}: put its parts under one"
            )));
        }
        let before = self.all.len();
        map.next_value_seed(SimPartsSeed {
            h: &mut *self.h,
            kind_word,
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
                "manufacturer {maker} under type {kind_word} has no parts \
                 under it: write its parts, or leave it out"
            )));
        }
        Ok(())
    }
}

/// A maker's parts, in a simulator file.
struct SimPartsSeed<'h, 'm, H: Handler> {
    /// The handler.
    h: &'h mut H,
    /// The type, as written.
    kind_word: &'m str,
    /// Its kind.
    kind: DHType,
    /// The maker.
    maker: &'m str,
    /// The type's devices so far.
    all: &'m mut Vec<H::Device>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for SimPartsSeed<'_, '_, H> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for SimPartsSeed<'_, '_, H> {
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
        while let Some(()) = seq.next_element_seed(SimPartSeed {
            h: &mut *self.h,
            kind_word: self.kind_word,
            kind: self.kind,
            maker: self.maker,
            parts: &mut parts,
            all: &mut *self.all,
        })? {}
        Ok(())
    }
}

/// One part of a maker, in a simulator file: `- part ina226:` and its
/// devices.
struct SimPartSeed<'h, 'm, H: Handler> {
    /// The handler.
    h: &'h mut H,
    /// The type, as written.
    kind_word: &'m str,
    /// Its kind.
    kind: DHType,
    /// The maker.
    maker: &'m str,
    /// The maker's parts so far, to refuse one written twice.
    parts: &'m mut BTreeSet<String>,
    /// The type's devices so far.
    all: &'m mut Vec<H::Device>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for SimPartSeed<'_, '_, H> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for SimPartSeed<'_, '_, H> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "a part of manufacturer {}, as `- part <number>:`, with its \
             devices under it",
            self.maker
        )
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let maker = self.maker;
        let Some(key) = map.next_key::<String>()? else {
            return Err(refuse(format!(
                "an entry of manufacturer {maker} is empty: it names a part, \
                 as `- part <number>:`, with its devices under it"
            )));
        };
        let number = match layer_in_key("part", &key) {
            Some(named) => named.map_err(refuse)?.to_string(),
            None => {
                return Err(refuse(format!(
                    "\"{key}\" is not a part: each entry of a maker is the \
                     word part, a space and the part number, as `- part \
                     ina226:`"
                )))
            }
        };
        if let Some(why) = chip::part_refused(self.kind, maker, &number) {
            return Err(refuse(why));
        }
        if !self.parts.insert(number.clone()) {
            return Err(refuse(format!(
                "part {number} is written twice under manufacturer {maker}: \
                 put its devices under one"
            )));
        }
        let part = crate::graph::PartOf {
            manufacturer: maker.to_string(),
            part: number.clone(),
        };
        let devices = map.next_value_seed(SimPartDevices {
            h: &mut *self.h,
            kind: self.kind_word,
            part: &part,
        })?;
        if let Some(more) = map.next_key::<String>()? {
            return Err(refuse(format!(
                "the entry for part {number} says {more} as well: it names \
                 one part, and its devices are the list under it"
            )));
        }
        if devices.is_empty() {
            return Err(refuse(format!(
                "part {number} under manufacturer {maker} has no devices \
                 under it: write its devices, or leave it out"
            )));
        }
        self.all.extend(devices);
        Ok(())
    }
}

/// The devices of one part, in a simulator file.
struct SimPartDevices<'h, 'k, H> {
    /// The handler.
    h: &'h mut H,
    /// Their type.
    kind: &'k str,
    /// Their maker and part.
    part: &'k crate::graph::PartOf,
}

impl<'de, H: Handler> DeserializeSeed<'de> for SimPartDevices<'_, '_, H> {
    type Value = Vec<H::Device>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for SimPartDevices<'_, '_, H> {
    type Value = Vec<H::Device>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "the list of part {}'s devices, each `- device: <name>`",
            self.part.part
        )
    }

    /// No devices, which the part refuses with a message of its own.
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut devices = Vec::new();
        while let Some(device) = seq.next_element_seed(DeviceSeed {
            h: &mut *self.h,
            kind: self.kind,
            part: Some(self.part),
        })? {
            devices.push(device);
        }
        Ok(devices)
    }
}

/// One simulated device.
struct DeviceSeed<'h, 'k, H> {
    /// The handler.
    h: &'h mut H,
    /// Its type.
    kind: &'k str,
    /// Its maker and part, for a hardware device.
    part: Option<&'k crate::graph::PartOf>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for DeviceSeed<'_, '_, H> {
    type Value = H::Device;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for DeviceSeed<'_, '_, H> {
    type Value = H::Device;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "a {} device, written {}",
            self.kind,
            Entry::Device.spelled(false)
        )
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let (name, settings) =
            entry_of(&mut map, Entry::Device, Some(self.kind))?;
        self.h
            .device(DeviceParts {
                device_type: self.kind.to_string(),
                part: self.part.cloned(),
                name,
                settings,
            })
            .map_err(refuse)
    }
}

/// The `world` section.
struct WorldSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for WorldSeed<'_, H> {
    type Value = Option<H::World>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for WorldSeed<'_, H> {
    type Value = Option<H::World>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the world: its ambient_temp and its physical")
    }

    /// The section's key with nothing after it, which is no world.
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let mut ambient_temp = None;
        let mut physical = None;
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            once(&mut seen, &key, "the world")?;
            match key.as_str() {
                "ambient_temp" => {
                    ambient_temp = map
                        .next_value_seed(Value {
                            what: "the world's ambient_temp",
                        })?
                        .map(|t| t.trim().to_string());
                }
                "physical" => {
                    physical =
                        Some(map.next_value_seed(PhysicalSeed(&mut *self.0))?);
                }
                _ => {
                    return Err(refuse(format!(
                        "the world holds ambient_temp and physical, and not \
                         {key}"
                    )))
                }
            }
        }
        let (components, connections) = physical.unwrap_or_default();
        self.0
            .world(WorldParts {
                ambient_temp,
                components,
                connections,
            })
            .map(Some)
            .map_err(refuse)
    }
}

/// The world's `physical`: its components and its connections.
struct PhysicalSeed<'h, H>(&'h mut H);

/// What [`PhysicalSeed`] reads: what was made of each type of components,
/// and of each connection.
type Physical<H> = (
    Vec<<H as Handler>::ComponentType>,
    Vec<<H as Handler>::Connection>,
);

impl<'de, H: Handler> DeserializeSeed<'de> for PhysicalSeed<'_, H> {
    type Value = Physical<H>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for PhysicalSeed<'_, H> {
    type Value = Physical<H>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the physical model: its components and connections")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok((Vec::new(), Vec::new()))
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let mut components = Vec::new();
        let mut connections = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            once(&mut seen, &key, "the physical model")?;
            match key.as_str() {
                "components" => {
                    components =
                        map.next_value_seed(ComponentsSeed(&mut *self.0))?;
                }
                "connections" => {
                    connections =
                        map.next_value_seed(ConnectionsSeed(&mut *self.0))?;
                }
                _ => {
                    return Err(refuse(format!(
                        "the physical model holds components and \
                         connections, and not {key}"
                    )))
                }
            }
        }
        Ok((components, connections))
    }
}

/// The physical model's `components`: a sequence of type entries.
struct ComponentsSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for ComponentsSeed<'_, H> {
    type Value = Vec<H::ComponentType>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for ComponentsSeed<'_, H> {
    type Value = Vec<H::ComponentType>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "a list of types, each `- type heater:` with its components"
        )
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut types: Vec<String> = Vec::new();
        let mut all = Vec::new();
        while let Some(made) = seq.next_element_seed(ComponentTypeSeed {
            h: &mut *self.0,
            types: &mut types,
        })? {
            all.push(made);
        }
        Ok(all)
    }
}

/// An entry of the components: `type heater:` and its components.
struct ComponentTypeSeed<'h, 't, H> {
    /// The handler.
    h: &'h mut H,
    /// The types read so far, to refuse one written twice.
    types: &'t mut Vec<String>,
}

impl<'de, H: Handler> DeserializeSeed<'de> for ComponentTypeSeed<'_, '_, H> {
    type Value = H::ComponentType;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for ComponentTypeSeed<'_, '_, H> {
    type Value = H::ComponentType;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "an entry of physical components naming a type, as `type \
             heater:`, with its components under it"
        )
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let Some(key) = map.next_key::<String>()? else {
            return Err(refuse(
                "an entry of physical components is empty: it names a type, \
                 as `- type heater:`, with its components under it",
            ));
        };
        let named = physical::type_in_key(&key).map_err(refuse)?;
        if self.types.contains(&named) {
            return Err(refuse(format!(
                "type {named} is written twice in physical components: put \
                 its components under one"
            )));
        }
        self.types.push(named.clone());
        let components = map.next_value_seed(ComponentList {
            h: &mut *self.h,
            kind: &named,
        })?;
        if let Some(more) = map.next_key::<String>()? {
            return Err(refuse(format!(
                "the entry for type {named} says {more} as well: an entry of \
                 physical components names one type, and its components are \
                 the list under it"
            )));
        }
        if components.is_empty() {
            return Err(refuse(format!(
                "type {named} in physical components has no components under \
                 it: write its components, or leave the type out"
            )));
        }
        self.h
            .component_type(ComponentTypeParts {
                key,
                component_type: named,
                components,
            })
            .map_err(refuse)
    }
}

/// The components of one type.
struct ComponentList<'h, 'k, H> {
    /// The handler.
    h: &'h mut H,
    /// Their type.
    kind: &'k str,
}

impl<'de, H: Handler> DeserializeSeed<'de> for ComponentList<'_, '_, H> {
    type Value = Vec<H::Component>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for ComponentList<'_, '_, H> {
    type Value = Vec<H::Component>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "the list of {} components, each `- component: <name>`",
            self.kind
        )
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut components = Vec::new();
        while let Some(component) = seq.next_element_seed(ComponentSeed {
            h: &mut *self.h,
            kind: self.kind,
        })? {
            components.push(component);
        }
        Ok(components)
    }
}

/// One component.
struct ComponentSeed<'h, 'k, H> {
    /// The handler.
    h: &'h mut H,
    /// Its type.
    kind: &'k str,
}

impl<'de, H: Handler> DeserializeSeed<'de> for ComponentSeed<'_, '_, H> {
    type Value = H::Component;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for ComponentSeed<'_, '_, H> {
    type Value = H::Component;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "a {} component, written `- component: <name>`",
            self.kind
        )
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let mut name: Option<String> = None;
        let mut seen = BTreeSet::new();
        let mut settings = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            let who = name
                .clone()
                .unwrap_or_else(|| format!("a {} component", self.kind));
            once(&mut seen, &key, &who)?;
            let what = format!("the {key} of {who}");
            // A selector switch's positions are a mapping: see
            // `crate::node::physical::selector_switch::positions_text`.
            if key == "positions" {
                let value = map.next_value_seed(Mapped {
                    what: &what,
                    expected: "a mapping of each position's name to its off \
                               value, such as { heater_a: false, heater_b: \
                               false }",
                    join:
                        crate::node::physical::selector_switch::positions_text,
                    scalar_too: false,
                })?;
                settings.push((key, Scalar::of(value)));
                continue;
            }
            let value = map.next_value_seed(Value { what: &what })?;
            if key == "component" {
                name = value;
            } else {
                settings.push((key, Scalar::of(value.unwrap_or_default())));
            }
        }
        let name = name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .ok_or_else(|| {
                refuse::<A::Error>(format!(
                    "a {} component has no name: write it as `- component: \
                     <name>`",
                    self.kind
                ))
            })?;
        self.h
            .component(ComponentParts {
                component_type: self.kind.to_string(),
                name,
                settings,
            })
            .map_err(refuse)
    }
}

/// The physical model's `connections`: a sequence of `from` and `to`.
struct ConnectionsSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for ConnectionsSeed<'_, H> {
    type Value = Vec<H::Connection>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for ConnectionsSeed<'_, H> {
    type Value = Vec<H::Connection>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list of connections, each `- { from: ..., to: ... }`")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut all = Vec::new();
        while let Some(made) =
            seq.next_element_seed(ConnectionSeed(&mut *self.0))?
        {
            all.push(made);
        }
        Ok(all)
    }
}

/// One connection.
struct ConnectionSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for ConnectionSeed<'_, H> {
    type Value = H::Connection;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for ConnectionSeed<'_, H> {
    type Value = H::Connection;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a connection, written `- { from: ..., to: ... }`")
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let said = scalars(&mut map, "a connection")?;
        let mut from = None;
        let mut to = None;
        for (key, value) in said {
            match key.as_str() {
                "from" => from = Some(value.as_str().to_string()),
                "to" => to = Some(value.as_str().to_string()),
                _ => {
                    return Err(refuse(format!(
                        "a connection is written `- {{ from: ..., to: ... }}`, \
                         and this one says {key}"
                    )))
                }
            }
        }
        let (Some(from), Some(to)) = (from, to) else {
            return Err(refuse(
                "a connection is an output and an input: write it as `- { \
                 from: ..., to: ... }`",
            ));
        };
        self.0
            .connection(ConnectionParts { from, to })
            .map_err(refuse)
    }
}

/// The `tcs-cfge` section.
struct EditorSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for EditorSeed<'_, H> {
    type Value = Option<H::Editor>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for EditorSeed<'_, H> {
    type Value = Option<H::Editor>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the tcs-cfge section: nodes and pages")
    }

    /// The section's key with nothing after it, which is no section.
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let mut nodes = Vec::new();
        let mut pages = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            once(&mut seen, &key, "the tcs-cfge section")?;
            match key.as_str() {
                "nodes" => {
                    let entries = map.next_value_seed(Entries {
                        what: "nodes",
                        names: &["x", "y"],
                    })?;
                    for (node, mut said) in entries {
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
                    }
                }
                "pages" => {
                    pages = map.next_value_seed(PagesSeed(&mut *self.0))?;
                }
                _ => {
                    return Err(refuse(format!(
                        "the tcs-cfge section of a simulator file holds nodes \
                         and pages, and not {key}"
                    )))
                }
            }
        }
        self.0
            .editor(EditorParts { nodes, pages })
            .map(Some)
            .map_err(refuse)
    }
}

/// The editor's `pages`: a mapping of each subdiagram to the components
/// drawn on its page.
struct PagesSeed<'h, H>(&'h mut H);

impl<'de, H: Handler> DeserializeSeed<'de> for PagesSeed<'_, H> {
    type Value = Vec<H::Page>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, H: Handler> Visitor<'de> for PagesSeed<'_, H> {
    type Value = Vec<H::Page>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the pages: each subdiagram and its components")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let mut all = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some(subdiagram) = map.next_key::<String>()? {
            once(&mut seen, &subdiagram, "the editor's pages")?;
            let what = format!("the page of {subdiagram}");
            let components = map
                .next_value_seed(Values { what: &what })?
                .into_iter()
                .map(|name| name.trim().to_string())
                .collect();
            all.push(
                self.0
                    .page(PageParts {
                        subdiagram,
                        components,
                    })
                    .map_err(refuse)?,
            );
        }
        Ok(all)
    }
}
