//! Reading a simulator file through callbacks, as a configuration is read:
//! see [`crate::graph::handler`], whose two layers these are again.
//!
//! - [`yaml`] and [`xml`] each have a `Handler`, a trait with one callback
//!   for each thing a simulator file holds, shaped to its language, and a
//!   `parse` that reads a file's text through one, calling it inner things
//!   first: a device before its type, every type before the file. A
//!   callback makes a value of the handler's own choosing, and is handed
//!   what was made of everything inside its thing.
//! - Each has a `Tree`, the handler that makes the [`SimConfigFile`] every
//!   program reads, and an `Observing`, which makes it and shows each thing
//!   to an `Observer` as it is made. [`parse`] reads a file with the tree.
//!
//! The readers check the file's shape -- its sections, how its devices,
//! groups and components are grouped and named, and that each says each
//! setting once -- with the rules here, which both languages state through
//! these functions, so that a handler is given only what is well formed.
//! What a setting's value may be is the tree's to say: it reads each
//! entry's settings with the setting's own reader, as it always has, so
//! that a handler of a program's own -- the editor's, which keeps half a
//! number as it is typed -- is given the words a file wrote.
//!
//! A world -- the physical model -- is written only in YAML, and a simulator
//! file in XML that writes one is refused before it is read: see
//! [`crate::sim_reshaped`].
//!
//! # How a simulator file writes its entries
//!
//! The simulated devices are grouped by type, and the groups of settings
//! are each named by the word `group`:
//!
//! ```yaml
//! simulated_device_groups:
//!   - group: zone_temps
//!     packet_interval: 100 ms
//!
//! simulated_devices:
//!   - type network:
//!       - device: temp_1
//!         protocol: udp
//!         group: zone_temps
//! ```
//!
//! ```xml
//! <simulated_device_groups>
//!     <group name="zone_temps">
//!         <packet_interval>100 ms</packet_interval>
//!     </group>
//! </simulated_device_groups>
//! <simulated_devices>
//!     <type name="network">
//!         <device name="temp_1">
//!             <protocol>udp</protocol>
//!             <group>zone_temps</group>
//!         </device>
//!     </type>
//! </simulated_devices>
//! ```
//!
//! A simulated device's type is the kind of the device it simulates, in the
//! configuration's word -- the type that device is written under there -- and
//! is said once, by the entry its devices are grouped under. It is the
//! configuration's and not this file's, and is said here only to be compared
//! with it: see [`crate::sim_config`], which refuses a device whose type the
//! configuration does not give it. A group says no type, a device's being the
//! one it is written under.
//!
//! The order of the types, of the devices of one and of the groups means
//! nothing: each list is held in name order, whatever order it is written
//! in.
//!
//! [`parse`]: crate::sim_handler::parse
//! [`xml`]: crate::sim_handler::xml
//! [`yaml`]: crate::sim_handler::yaml

pub mod xml;
pub mod yaml;

#[cfg(test)]
mod tests;

use serde::de::value::{Error as ValueError, MapDeserializer};
use serde::de::{DeserializeOwned, IntoDeserializer, Visitor};
use serde::Deserializer;

use crate::format::ConfigFormat;
use crate::sim_config::SimConfigFile;
use crate::types::DHType;
use crate::{Scalar, TcsResult};

/// Reads a simulator file's text into the tree every program reads.
///
/// # Arguments
///
/// * `format` - What it is written in.
/// * `text`   - The file's text.
///
/// # Returns
///
/// The file.
///
/// # Errors
///
/// What the reader for `format` refuses, with where.
pub fn parse(format: ConfigFormat, text: &str) -> TcsResult<SimConfigFile> {
    match format {
        ConfigFormat::Yaml => yaml::parse(text, &mut yaml::Tree),
        ConfigFormat::Xml => xml::parse(text, &mut xml::Tree),
    }
}

/// The sections of a simulator file, as YAML writes them, in the order a
/// file writes them. XML has every one but `world`.
pub const SECTIONS: &[&str] = &[
    "description",
    "tcspecial",
    "tcs-sim",
    "gateway",
    "world",
    "simulated_device_groups",
    "simulated_devices",
    "tcs-cfge",
];

/// One of the sections that are a mapping of settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settings {
    /// `tcspecial`: what every program of the run is told of it.
    Tcspecial,
    /// `tcs-sim`: what tcs-sim itself is configured with.
    TcsSim,
    /// `gateway`: bit errors on the link to the ground.
    Gateway,
}

impl Settings {
    /// Names the section as a file does.
    ///
    /// # Returns
    ///
    /// `tcspecial`, `tcs-sim` or `gateway`.
    pub fn name(self) -> &'static str {
        match self {
            Settings::Tcspecial => "tcspecial",
            Settings::TcsSim => "tcs-sim",
            Settings::Gateway => "gateway",
        }
    }

    /// The section a file's word names, if it is one of these.
    ///
    /// # Arguments
    ///
    /// * `key` - The word.
    ///
    /// # Returns
    ///
    /// The section, or `None`.
    pub fn of(key: &str) -> Option<Settings> {
        match key {
            "tcspecial" => Some(Settings::Tcspecial),
            "tcs-sim" => Some(Settings::TcsSim),
            "gateway" => Some(Settings::Gateway),
            _ => None,
        }
    }
}

/// An entry of a simulated device list or a group list: which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    /// A simulated device, of `simulated_devices`.
    Device,
    /// A group of settings, of `simulated_device_groups`.
    Group,
}

impl Entry {
    /// The word a YAML entry is named by, and an XML entry's element.
    ///
    /// # Returns
    ///
    /// `device` or `group`.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Entry::Device => "device",
            Entry::Group => "group",
        }
    }

    /// What an entry is, as a message says it.
    ///
    /// # Returns
    ///
    /// `simulated device` or `simulated device group`.
    pub(crate) fn what(self) -> &'static str {
        match self {
            Entry::Device => "simulated device",
            Entry::Group => "simulated device group",
        }
    }

    /// How an entry is named, in a language.
    ///
    /// # Arguments
    ///
    /// * `xml` - Whether the language is XML.
    ///
    /// # Returns
    ///
    /// `` `- device: <name>` `` or `<device name="...">`.
    pub(crate) fn spelled(self, xml: bool) -> String {
        let word = self.word();
        if xml {
            format!("<{word} name=\"...\">")
        } else {
            format!("`- {word}: <name>`")
        }
    }

    /// The list such entries are written in.
    ///
    /// # Returns
    ///
    /// `simulated_devices` or `simulated_device_groups`.
    pub(crate) fn list(self) -> &'static str {
        match self {
            Entry::Device => "simulated_devices",
            Entry::Group => "simulated_device_groups",
        }
    }
}

/// Says what to tell a file whose top level writes a word that is not a
/// section.
///
/// # Arguments
///
/// * `key` - The word.
/// * `xml` - Whether the file is XML, which has no world.
///
/// # Returns
///
/// The message: what the thermal masses are now, for `thermal_mass`, and
/// otherwise the sections there are, with the other spelling of the word
/// where that is one.
pub(crate) fn unknown_section(key: &str, xml: bool) -> String {
    if key == "thermal_mass" {
        return crate::sim_config::MOVED_THERMAL_MASS.to_string();
    }
    let sections: Vec<&str> = SECTIONS
        .iter()
        .copied()
        .filter(|s| !(xml && *s == "world"))
        .collect();
    let hint = crate::graph::spelled(key, |other| sections.contains(&other))
        .map(|hint| format!(" ({hint})"))
        .unwrap_or_default();
    format!(
        "{key} is not a section of a simulator file{hint}: the sections are \
         {}",
        sections.join(", ")
    )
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
    format!("{key} is written twice: a simulator file has each section once")
}

/// Says what is wrong with the type a simulated device type names, if
/// anything.
///
/// # Arguments
///
/// * `named` - The type: the kind of the devices written under it.
///
/// # Returns
///
/// Nothing, where it is a kind tcs-sim can simulate.
///
/// # Errors
///
/// A message naming the kinds there are, or saying a type is one word.
pub(crate) fn kind_of(named: &str) -> Result<(), String> {
    if DHType::from_spelling(named).is_some() {
        return Ok(());
    }
    if named.trim().is_empty() || named.chars().any(char::is_whitespace) {
        return Err(format!(
            "\"{named}\" is not a type: a type is one word, the kind of the \
             devices written under it"
        ));
    }
    Err(format!(
        "{named} is not a kind of device that can be simulated, which are {}",
        DHType::spellings()
    ))
}

/// Says what to tell a file that writes a simulated device type twice.
///
/// # Arguments
///
/// * `named` - The type.
/// * `xml`   - Whether the file is XML.
///
/// # Returns
///
/// The message.
pub(crate) fn device_type_twice(named: &str, xml: bool) -> String {
    let list = if xml {
        "<simulated_devices>"
    } else {
        "simulated_devices"
    };
    format!(
        "type {named} is written twice in {list}: put its devices under one"
    )
}

/// Says what to tell a file whose simulated device type has no devices.
///
/// # Arguments
///
/// * `named` - The type.
/// * `xml`   - Whether the file is XML.
///
/// # Returns
///
/// The message.
pub(crate) fn no_devices(named: &str, xml: bool) -> String {
    if xml {
        format!(
            "type {named} in <simulated_devices> has no devices in it: \
             write its devices, or leave the type out"
        )
    } else {
        format!(
            "type {named} in simulated_devices has no devices under it: \
             write its devices, or leave the type out"
        )
    }
}

/// Says what to tell an entry with no name.
///
/// # Arguments
///
/// * `entry` - Which entry.
/// * `kind`  - A device's type, which the message names; `None` for a
///             group.
/// * `xml`   - Whether the file is XML.
///
/// # Returns
///
/// The message.
pub(crate) fn unnamed(entry: Entry, kind: Option<&str>, xml: bool) -> String {
    let what = match kind {
        Some(kind) => format!("a {kind} device"),
        None => format!("a {}", entry.what()),
    };
    format!("{what} has no name: write it as {}", entry.spelled(xml))
}

/// Says what is wrong with a word an entry writes beside its settings, if
/// anything: its name written another way, or a type of its own.
///
/// # Arguments
///
/// * `entry` - Which entry.
/// * `key`   - The word: a YAML key, or an XML element's or attribute's
///             name, an attribute's with `@` before it.
/// * `xml`   - Whether the file is XML.
///
/// # Returns
///
/// The message, or `None` for a word that may be a setting.
pub(crate) fn not_a_setting(
    entry: Entry,
    key: &str,
    xml: bool,
) -> Option<String> {
    let what = entry.what();
    let spelled = entry.spelled(xml);
    let said = if !xml {
        format!("`{key}:`")
    } else if let Some(attribute) = key.strip_prefix('@') {
        format!("the attribute {attribute}")
    } else {
        format!("<{key}>")
    };
    match key {
        "name" | "@name" => {
            Some(format!("a {what} is named as {spelled}, and not by {said}"))
        }
        "type" | "@type" => Some(match entry {
            Entry::Device => format!(
                "a simulated device says no type of its own: its type is \
                 the type it is written under, and here it says {said}"
            ),
            Entry::Group => format!(
                "a simulated device group says no type: a device's type is \
                 the type it is written under, and here it says {said}"
            ),
        }),
        "device" if !xml => Some(format!(
            "a {what} is written {spelled}, and this one says `device:`"
        )),
        attribute if attribute.starts_with('@') => Some(format!(
            "<{}> has a name attribute and no other, and this one has {said}: \
             write it as an element inside the entry",
            entry.word()
        )),
        _ => None,
    }
}

/// What an entry says: each setting and its value as written, in the order
/// written.
pub(crate) type Said = Vec<(String, Scalar)>;

/// The settings an XML element may give as its `value` attribute, rather
/// than as its text: `<enable value="true"/>`.
pub(crate) const VALUED: &[&str] = &["enable"];

/// Says what to tell a file that writes a setting twice.
///
/// # Arguments
///
/// * `who` - What says it: "the tcs-sim section", "temp_1".
/// * `key` - The setting.
///
/// # Returns
///
/// The message.
pub(crate) fn setting_twice(who: &str, key: &str) -> String {
    format!("{who} states {key} twice")
}

/// Reads a structure from settings, each with its value as a file wrote
/// it, by the structure's own reader: so a setting is checked as it always
/// was, whichever language wrote it and whoever gathered the words.
///
/// # Arguments
///
/// * `settings` - Each setting and its value.
///
/// # Returns
///
/// The structure.
///
/// # Errors
///
/// What its reader refuses: a setting it does not have, one it requires
/// and is not given, or a value it cannot read.
pub(crate) fn settings_into<T: DeserializeOwned>(
    settings: Vec<(String, Scalar)>,
) -> Result<T, String> {
    let entries = settings
        .into_iter()
        .map(|(key, value)| (key, Text(value.as_str().to_string())));
    T::deserialize(MapDeserializer::<_, ValueError>::new(entries))
        .map_err(|e| e.to_string())
}

/// A setting's value as a file wrote it, read as a string or, by a reader
/// asking whether it is there, as one that is.
struct Text(String);

impl<'de> IntoDeserializer<'de, ValueError> for Text {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

impl<'de> Deserializer<'de> for Text {
    type Error = ValueError;

    fn deserialize_any<V: Visitor<'de>>(
        self,
        visitor: V,
    ) -> Result<V::Value, ValueError> {
        visitor.visit_string(self.0)
    }

    /// A setting written is a setting there, whatever its value; a blank
    /// one is the setting's own reader's to make nothing of.
    fn deserialize_option<V: Visitor<'de>>(
        self,
        visitor: V,
    ) -> Result<V::Value, ValueError> {
        visitor.visit_some(self)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}
