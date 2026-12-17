//! Reading a simulator file written in XML through callbacks shaped to XML.
//!
//! A simulator file's XML is a `<simulator>` element of sections: three of
//! them -- `<tcspecial>`, `<tcs-sim>` and `<gateway>` -- each an element of
//! settings, each setting an element with its value as its text; the groups
//! a `<simulated_device_groups>` of `<group name="...">` elements; and the
//! simulated devices a `<simulated_devices>` of `<type name="...">`
//! elements, each holding its `<device name="...">` elements, a group's
//! and a device's settings written as a section's are. `<enable>` may give
//! its value as an attribute instead, `<enable value="true"/>`. There is no
//! world in XML, nor an editor's section, which places a world's
//! components. [`parse`] reads that shape from the parser's events and
//! calls a [`Handler`] for each thing, bottom-up; [`Tree`] makes the
//! [`SimConfigFile`] every program reads, the same one the YAML spelling
//! of the file makes.
//!
//! Each part a callback is given says where its element starts, and a
//! refusal is reported at the line and column of the element it is about.

use std::collections::BTreeSet;

use super::yaml::{
    device_made, file_made, group_made, settings_made, MadeSettings,
};
use super::{
    device_type_twice, kind_of, no_devices, not_a_setting, section_twice,
    setting_twice, unknown_section, unnamed, Entry, Said, Settings, SECTIONS,
    VALUED,
};
pub use crate::graph::handler::xml::Position;
use crate::graph::handler::xml::{failed, Content, Element, Reader, Step};
use crate::graph::PartOf;
use crate::node::chip;
use crate::sim_config::{SimConfigFile, SimDevice, SimGroup};
use crate::types::DHType;
use crate::{Scalar, TcsResult};

/// What a callback returns: what the handler made of a thing, or why it
/// refuses the file, in words the reader puts the line and column beside.
pub type Made<T> = Result<T, String>;

/// One callback for each thing an XML simulator file holds.
///
/// Each associated type is what the handler makes of such a thing, and the
/// callback makes it from the thing's parts: its element's attributes and
/// text, and what the handler made of each element inside it, which were
/// handed to their own callbacks first. A type a handler has no use for can
/// be `()`. A callback that returns an error stops the reading, and
/// [`parse`] returns it, at the element the parts came from.
pub trait Handler {
    /// What a section of settings is made into.
    type Settings;
    /// What a group of settings is made into.
    type Group;
    /// What a simulated device is made into.
    type Device;
    /// What a `<type>` of simulated devices is made into.
    type DeviceType;
    /// What the file is made into.
    type File;

    /// Makes something of a section of settings: `<tcspecial>`,
    /// `<tcs-sim>` or `<gateway>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Which section, its settings, and where it starts.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn settings(&mut self, parts: SettingsParts) -> Made<Self::Settings>;

    /// Makes something of a `<group>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its name, settings, and where it starts.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn group(&mut self, parts: GroupParts) -> Made<Self::Group>;

    /// Makes something of a `<device>`.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its type, name, settings, and where it starts.
    ///
    /// # Returns
    ///
    /// What the handler makes of it.
    ///
    /// # Errors
    ///
    /// The handler's refusal, which stops the reading.
    fn device(&mut self, parts: DeviceParts) -> Made<Self::Device>;

    /// Makes something of a `<type>` of simulated devices.
    ///
    /// # Arguments
    ///
    /// * `parts` - The type, what was made of its devices, and where it
    ///             starts.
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

    /// Makes something of the file.
    ///
    /// # Arguments
    ///
    /// * `parts` - Its attributes, its description, and what was made of
    ///             each section.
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

/// A section of settings: an element of elements, each with its text.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsParts {
    /// Which section.
    pub section: Settings,
    /// Each element's name and its text, in the order written, each once.
    pub settings: Vec<(String, Scalar)>,
    /// Where the section starts.
    pub at: Position,
}

/// A `<group name="zone_temps">` and its settings.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupParts {
    /// The `name` attribute.
    pub name: String,
    /// Each element's name and its value, in the order written, each once.
    pub settings: Vec<(String, Scalar)>,
    /// Where it starts.
    pub at: Position,
}

/// A `<device name="temp_1">` and its settings, in a `<type>`.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceParts {
    /// Its type, from the `<type>` it is in.
    pub device_type: String,
    /// The maker and part it is in, for a hardware device.
    pub part: Option<PartOf>,
    /// The `name` attribute.
    pub name: String,
    /// Each element's name and its value, in the order written, each once:
    /// its settings, its `<group>` and its `<configuration>`.
    pub settings: Vec<(String, Scalar)>,
    /// Where it starts.
    pub at: Position,
}

/// A `<type name="network">` of `<simulated_devices>`, and its devices.
pub struct DeviceTypeParts<H: Handler + ?Sized> {
    /// The `name` attribute: the type.
    pub name: String,
    /// What was made of each device, in the order written.
    pub devices: Vec<H::Device>,
    /// Where it starts.
    pub at: Position,
}

/// The `<simulator>` element: its attributes and its sections.
pub struct FileParts<H: Handler + ?Sized> {
    /// The `xmlns:xsi` attribute, which binds the schema namespace.
    pub xml_schema_namespace: Option<String>,
    /// The `xsi:noNamespaceSchemaLocation` attribute: the schema.
    pub xml_schema_location: Option<String>,
    /// The `<description>`'s text, trimmed.
    pub description: Option<String>,
    /// What was made of `<tcspecial>`, where the file has it.
    pub tcspecial: Option<H::Settings>,
    /// What was made of `<tcs-sim>`, where the file has it.
    pub tcs_sim: Option<H::Settings>,
    /// What was made of `<gateway>`, where the file has it.
    pub gateway: Option<H::Settings>,
    /// What was made of each `<group>`.
    pub groups: Vec<H::Group>,
    /// What was made of each `<type>` of `<simulated_devices>`.
    pub devices: Vec<H::DeviceType>,
    /// Where `<simulator>` starts.
    pub at: Position,
}

/// Reads one simulated device.
///
/// # Arguments
///
/// * `r`       - The reader.
/// * `h`       - The handler.
/// * `device`  - The `<device>` element.
/// * `named`   - Its type.
/// * `part`    - Its maker and part, for a hardware device.
///
/// # Returns
///
/// What the handler made of it.
///
/// # Errors
///
/// What [`entry_of`] refuses, and the handler's refusal.
fn sim_device<H: Handler>(
    r: &mut Reader,
    h: &mut H,
    device: &Element,
    named: &str,
    part: Option<&PartOf>,
) -> Step<H::Device> {
    let (name, settings) = entry_of(r, device, Entry::Device, Some(named))?;
    let at = r.at(device.offset);
    h.device(DeviceParts {
        device_type: named.to_string(),
        part: part.cloned(),
        name,
        settings,
        at,
    })
    .map_err(|why| device.fail(why))
}

/// Reads one maker of a hardware type's simulated devices, `<manufacturer
/// name="ti">`, and its parts' devices.
///
/// # Arguments
///
/// * `r`        - The reader.
/// * `h`        - The handler.
/// * `element`  - The element.
/// * `named`    - The type.
/// * `kind`     - Its kind.
/// * `makers`   - The type's makers so far, to refuse one said twice.
/// * `devices`  - The type's devices so far, which this maker's join.
///
/// # Returns
///
/// `Ok(())` once its devices are read.
///
/// # Errors
///
/// Anything but a maker, a maker or part with no name or said twice or
/// empty, a refused part, and a device's refusal.
fn sim_maker<H: Handler>(
    r: &mut Reader,
    h: &mut H,
    element: &Element,
    named: &str,
    kind: DHType,
    makers: &mut BTreeSet<String>,
    devices: &mut Vec<H::Device>,
) -> Step<()> {
    if element.name != "manufacturer" {
        let why = if element.name == Entry::Device.word() {
            format!(
                "{} {named} device is hardware, and is written inside the \
                 maker and part its node is inside in the configuration: \
                 <manufacturer name=\"ti\">, then <part name=\"ina226\">, \
                 then the device",
                kind.article()
            )
        } else {
            format!(
                "a <type name=\"{named}\"> holds <manufacturer \
                 name=\"...\"> elements, and this one has <{}>",
                element.name
            )
        };
        return Err(element.fail(why));
    }
    element.only(&["name"])?;
    let maker = element.attribute("name").ok_or_else(|| {
        element.fail(
            "a <manufacturer> has no name: write it as <manufacturer \
             name=\"...\">",
        )
    })?;
    if let Some(why) = chip::maker_refused(&maker) {
        return Err(element.fail(why));
    }
    if !makers.insert(maker.clone()) {
        return Err(element.fail(format!(
            "manufacturer {maker} is written twice in type {named}: put its \
             parts in one"
        )));
    }
    let before = devices.len();
    let mut parts = BTreeSet::new();
    r.children(element, |r, child| {
        if child.name != "part" {
            return Err(child.fail(format!(
                "a <manufacturer> holds <part name=\"...\"> elements, and \
                 this one has <{}>",
                child.name
            )));
        }
        child.only(&["name"])?;
        let number = child.attribute("name").ok_or_else(|| {
            child.fail("a <part> has no name: write it as <part name=\"...\">")
        })?;
        if let Some(why) = chip::part_refused(kind, &maker, &number) {
            return Err(child.fail(why));
        }
        if !parts.insert(number.clone()) {
            return Err(child.fail(format!(
                "part {number} is written twice in manufacturer {maker}: put \
                 its devices in one"
            )));
        }
        let part = PartOf {
            manufacturer: maker.clone(),
            part: number.clone(),
        };
        let had = devices.len();
        r.children(&child, |r, device| {
            if device.name != Entry::Device.word() {
                return Err(device.fail(format!(
                    "a <part> holds <device name=\"...\"> elements, and \
                     this one has <{}>",
                    device.name
                )));
            }
            devices.push(sim_device(r, h, &device, named, Some(&part))?);
            Ok(())
        })?;
        if devices.len() == had {
            return Err(child.fail(format!(
                "part {number} in manufacturer {maker} has no devices in it: \
                 write its devices, or leave it out"
            )));
        }
        Ok(())
    })?;
    if devices.len() == before {
        return Err(element.fail(format!(
            "manufacturer {maker} in type {named} has no parts in it: write \
             its parts, or leave it out"
        )));
    }
    Ok(())
}

/// Reads an XML simulator file through a handler.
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
/// [`crate::TcsError::Xml`], with the line and column, for text that is not
/// XML, a file not in a simulator file's shape, and a handler's refusal.
pub fn parse<H: Handler>(text: &str, handler: &mut H) -> TcsResult<H::File> {
    let mut reader = Reader::new(text);
    file(&mut reader, handler).map_err(|fail| failed(text, fail))
}

/// The handler that makes the tree every program reads: a
/// [`SimConfigFile`], as the YAML's tree makes it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tree;

impl Handler for Tree {
    type Settings = MadeSettings;
    type Group = SimGroup;
    type Device = SimDevice;
    type DeviceType = Vec<SimDevice>;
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

    /// Makes the file, which has no world and no editor's section.
    fn file(&mut self, parts: FileParts<Self>) -> Made<SimConfigFile> {
        Ok(file_made(
            parts.description,
            [parts.tcspecial, parts.tcs_sim, parts.gateway]
                .into_iter()
                .flatten(),
            None,
            parts.groups,
            parts.devices,
            None,
        ))
    }
}

impl<H: Handler + ?Sized> DeviceTypeParts<H> {
    /// Gives the same parts as another handler's, one that makes a type's
    /// simulated devices as this one does: so a handler can hand its parts on
    /// to another, as [`Observing`] hands them to [`Tree`].
    ///
    /// # Returns
    ///
    /// The parts, unchanged.
    pub fn retyped<G: Handler<Device = H::Device> + ?Sized>(
        self,
    ) -> DeviceTypeParts<G> {
        DeviceTypeParts {
            name: self.name,
            devices: self.devices,
            at: self.at,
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
                Group = H::Group,
                DeviceType = H::DeviceType,
            > + ?Sized,
    >(
        self,
    ) -> FileParts<G> {
        FileParts {
            xml_schema_namespace: self.xml_schema_namespace,
            xml_schema_location: self.xml_schema_location,
            description: self.description,
            tcspecial: self.tcspecial,
            tcs_sim: self.tcs_sim,
            gateway: self.gateway,
            groups: self.groups,
            devices: self.devices,
            at: self.at,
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
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn settings(&mut self, v: &MadeSettings, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees a group of settings, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn group(&mut self, v: &SimGroup, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees a simulated device, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn device(&mut self, v: &SimDevice, at: Position) -> Made<()> {
        let _ = (v, at);
        Ok(())
    }

    /// Sees a type's simulated devices, just made.
    ///
    /// # Arguments
    ///
    /// * `v`  - What was made.
    /// * `at` - Where its element starts.
    ///
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn device_type(&mut self, v: &Vec<SimDevice>, at: Position) -> Made<()> {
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
    /// # Returns
    ///
    /// Nothing, where it sees nothing wrong.
    ///
    /// # Errors
    ///
    /// A refusal the observer gives; reading the file stops with it.
    fn file(&mut self, v: &SimConfigFile, at: Position) -> Made<()> {
        let _ = (v, at);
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
    type File = SimConfigFile;

    /// Makes a section of settings as [`Tree`] does, and shows it to the
    /// observer.
    fn settings(&mut self, parts: SettingsParts) -> Made<MadeSettings> {
        let at = parts.at;
        let v = Tree.settings(parts)?;
        self.0.settings(&v, at)?;
        Ok(v)
    }

    /// Makes a group of settings as [`Tree`] does, and shows it to the
    /// observer.
    fn group(&mut self, parts: GroupParts) -> Made<SimGroup> {
        let at = parts.at;
        let v = Tree.group(parts)?;
        self.0.group(&v, at)?;
        Ok(v)
    }

    /// Makes a simulated device as [`Tree`] does, and shows it to the
    /// observer.
    fn device(&mut self, parts: DeviceParts) -> Made<SimDevice> {
        let at = parts.at;
        let v = Tree.device(parts)?;
        self.0.device(&v, at)?;
        Ok(v)
    }

    /// Makes a type's simulated devices as [`Tree`] does, and shows it to the
    /// observer.
    fn device_type(
        &mut self,
        parts: DeviceTypeParts<Self>,
    ) -> Made<Vec<SimDevice>> {
        let at = parts.at;
        let v = Tree.device_type(parts.retyped())?;
        self.0.device_type(&v, at)?;
        Ok(v)
    }

    /// Makes the whole file as [`Tree`] does, and shows it to the observer.
    fn file(&mut self, parts: FileParts<Self>) -> Made<SimConfigFile> {
        let at = parts.at;
        let v = Tree.file(parts.retyped())?;
        self.0.file(&v, at)?;
        Ok(v)
    }
}

// ---- The reader -------------------------------------------------------------

/// Reads a whole file.
///
/// # Arguments
///
/// * `r` - The reader, at the start.
/// * `h` - The handler.
///
/// # Returns
///
/// What the handler made of it.
///
/// # Errors
///
/// Whatever the reader or the handler refuses.
fn file<H: Handler>(r: &mut Reader, h: &mut H) -> Step<H::File> {
    let root = r.root("simulator", "a simulator file")?;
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
        tcspecial: None,
        tcs_sim: None,
        gateway: None,
        groups: Vec::new(),
        devices: Vec::new(),
        at: r.at(root.offset),
    };
    let mut seen = BTreeSet::new();
    r.children(&root, |r, section| {
        let name = section.name.as_str();
        if name == "tcs-cfge" {
            return Err(section.fail(
                "<tcs-cfge> places the components of a simulator file's \
                 world, and a world is written only in YAML: write this \
                 simulator file in YAML, named .yaml, to place components",
            ));
        }
        if !SECTIONS.contains(&name) || name == "world" {
            return Err(section.fail(unknown_section(name, true)));
        }
        if !seen.insert(name.to_string()) {
            return Err(section.fail(section_twice(name)));
        }
        if let Some(which) = Settings::of(name) {
            let made = settings(r, h, &section, which)?;
            match which {
                Settings::Tcspecial => parts.tcspecial = made,
                Settings::TcsSim => parts.tcs_sim = made,
                Settings::Gateway => parts.gateway = made,
            }
            return Ok(());
        }
        match name {
            "description" => {
                section.only(&[])?;
                parts.description = Some(r.prose_of(&section)?);
            }
            "simulated_device_groups" => {
                section.only(&[])?;
                parts.groups = groups(r, h, &section)?;
            }
            _ => {
                section.only(&[])?;
                parts.devices = device_types(r, h, &section)?;
            }
        }
        Ok(())
    })?;
    r.end("simulator", "a simulator file")?;
    h.file(parts).map_err(|why| root.fail(why))
}

/// Reads the settings an element holds: each an element with its value,
/// as its text or, for one of [`VALUED`], its `value` attribute.
///
/// # Arguments
///
/// * `r`       - The reader, inside the element.
/// * `element` - The element.
/// * `who`     - What says the settings, for the messages.
///
/// # Returns
///
/// Each setting and its value, in the order written.
///
/// # Errors
///
/// Text beside the settings, a setting said twice or with an attribute it
/// may not have, and an element inside a setting.
fn settings_in(
    r: &mut Reader,
    element: &Element,
    who: &str,
) -> Step<Vec<(String, Element, Scalar)>> {
    // A chip's connects may be a mapping, a terminal for each thing it
    // measures: see `crate::sim_config::measured_text`.
    let connects = ("connects", crate::sim_config::measured_text as _);
    let said = match r.content_mapping(element, Some(connects))? {
        Content::Text(text) if text.is_empty() => Vec::new(),
        Content::Text(text) => {
            return Err(element.fail(format!(
                "<{}> holds its settings, each an element, and not the text \
                 \"{text}\"",
                element.name
            )))
        }
        Content::Elements(elements) => elements,
    };
    let mut seen = BTreeSet::new();
    let mut all = Vec::new();
    for (setting, text) in said {
        if !seen.insert(setting.name.clone()) {
            return Err(setting.fail(setting_twice(who, &setting.name)));
        }
        let value = if VALUED.contains(&setting.name.as_str()) {
            setting.only(&["value"])?;
            match (setting.attribute("value"), text.is_empty()) {
                (Some(value), true) => value.trim().to_string(),
                (None, _) => text,
                (Some(_), false) => {
                    return Err(setting.fail(format!(
                        "<{}> gives its value as its value attribute or as \
                         its text, and this one gives both",
                        setting.name
                    )))
                }
            }
        } else {
            setting.only(&[])?;
            text
        };
        let name = setting.name.clone();
        all.push((name, setting, Scalar::of(value)));
    }
    Ok(all)
}

/// Reads a section of settings.
///
/// # Arguments
///
/// * `r`       - The reader, inside the section.
/// * `h`       - The handler.
/// * `element` - The section.
/// * `which`   - Which section it is.
///
/// # Returns
///
/// What the handler made of it.
///
/// # Errors
///
/// What [`settings_in`] refuses, and the handler's refusal.
fn settings<H: Handler>(
    r: &mut Reader,
    h: &mut H,
    element: &Element,
    which: Settings,
) -> Step<Option<H::Settings>> {
    element.only(&[])?;
    let who = format!("<{}>", element.name);
    let settings = settings_in(r, element, &who)?
        .into_iter()
        .map(|(name, _, value)| (name, value))
        .collect();
    h.settings(SettingsParts {
        section: which,
        settings,
        at: r.at(element.offset),
    })
    .map(Some)
    .map_err(|why| element.fail(why))
}

/// Reads an entry of the devices or the groups: its name and settings.
///
/// # Arguments
///
/// * `r`       - The reader, inside the entry.
/// * `element` - The entry's element.
/// * `entry`   - Which kind of entry.
/// * `kind`    - A device's type; `None` for a group.
///
/// # Returns
///
/// Its name and its settings.
///
/// # Errors
///
/// No name, an attribute or an element that may not be a setting, and what
/// [`settings_in`] refuses.
fn entry_of(
    r: &mut Reader,
    element: &Element,
    entry: Entry,
    kind: Option<&str>,
) -> Step<(String, Said)> {
    for (attribute, _) in &element.attributes {
        if attribute != "name" {
            let why = not_a_setting(entry, &format!("@{attribute}"), true)
                .unwrap_or_default();
            return Err(element.fail(why));
        }
    }
    let name = element
        .attribute("name")
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    let who = name
        .clone()
        .unwrap_or_else(|| format!("a {}", entry.what()));
    let mut settings = Vec::new();
    for (key, setting, value) in settings_in(r, element, &who)? {
        if let Some(why) = not_a_setting(entry, &key, true) {
            return Err(setting.fail(why));
        }
        settings.push((key, value));
    }
    let name = name.ok_or_else(|| element.fail(unnamed(entry, kind, true)))?;
    Ok((name, settings))
}

/// Reads `<simulated_device_groups>`.
///
/// # Arguments
///
/// * `r`       - The reader, inside the section.
/// * `h`       - The handler.
/// * `element` - The section.
///
/// # Returns
///
/// What the handler made of each group.
///
/// # Errors
///
/// Anything in it but `<group>` elements, what [`entry_of`] refuses, and
/// the handler's refusal.
fn groups<H: Handler>(
    r: &mut Reader,
    h: &mut H,
    element: &Element,
) -> Step<Vec<H::Group>> {
    let mut all = Vec::new();
    r.children(element, |r, group| {
        if group.name != Entry::Group.word() {
            return Err(group.fail(format!(
                "<{}> holds <group name=\"...\"> elements and nothing else, \
                 and this one holds <{}>",
                Entry::Group.list(),
                group.name
            )));
        }
        let (name, settings) = entry_of(r, &group, Entry::Group, None)?;
        let at = r.at(group.offset);
        all.push(
            h.group(GroupParts { name, settings, at })
                .map_err(|why| group.fail(why))?,
        );
        Ok(())
    })?;
    Ok(all)
}

/// Reads `<simulated_devices>`.
///
/// # Arguments
///
/// * `r`       - The reader, inside the section.
/// * `h`       - The handler.
/// * `element` - The section.
///
/// # Returns
///
/// What the handler made of each `<type>`.
///
/// # Errors
///
/// Anything in it but `<type>` elements, a type there is none of, written
/// twice or with no devices, what [`entry_of`] refuses, and the handler's
/// refusal.
fn device_types<H: Handler>(
    r: &mut Reader,
    h: &mut H,
    element: &Element,
) -> Step<Vec<H::DeviceType>> {
    let mut all = Vec::new();
    let mut types: Vec<String> = Vec::new();
    r.children(element, |r, typed| {
        if typed.name != "type" {
            return Err(typed.fail(format!(
                "<{}> holds <type name=\"...\"> elements and nothing else, \
                 and this one holds <{}>",
                Entry::Device.list(),
                typed.name
            )));
        }
        typed.only(&["name"])?;
        let named = typed.attribute("name").ok_or_else(|| {
            typed.fail(
                "a <type> in <simulated_devices> has no name: write it as \
                 <type name=\"...\">",
            )
        })?;
        kind_of(&named).map_err(|why| typed.fail(why))?;
        if types.contains(&named) {
            return Err(typed.fail(device_type_twice(&named, true)));
        }
        types.push(named.clone());
        let mut devices = Vec::new();
        let device = DHType::from_spelling(&named).filter(|k| k.is_hardware());
        if let Some(kind) = device {
            // A hardware type's devices are inside its makers and parts, as
            // its nodes are in the configuration.
            let mut makers = BTreeSet::new();
            r.children(&typed, |r, maker| {
                sim_maker(r, h, &maker, &named, kind, &mut makers, &mut devices)
            })?;
        } else {
            r.children(&typed, |r, device| {
                if device.name != Entry::Device.word() {
                    return Err(device.fail(format!(
                        "a <type> in <simulated_devices> holds <device \
                         name=\"...\"> elements and has a name attribute, \
                         and nothing else: this one has <{}>",
                        device.name
                    )));
                }
                devices.push(sim_device(r, h, &device, &named, None)?);
                Ok(())
            })?;
        }
        if devices.is_empty() {
            return Err(typed.fail(no_devices(&named, true)));
        }
        let at = r.at(typed.offset);
        all.push(
            h.device_type(DeviceTypeParts {
                name: named,
                devices,
                at,
            })
            .map_err(|why| typed.fail(why))?,
        );
        Ok(())
    })?;
    Ok(all)
}
