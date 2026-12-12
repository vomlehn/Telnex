//! echo-callbacks: echoes a configuration file from the callbacks
//! tcsprotocol calls for each part of it as it reads, then checks that the
//! echo matches the file.
//!
//! `tcsprotocol::graph::handler::yaml::parse` and `xml::parse` read a file
//! from the inside out, calling the handler's callback for each part once
//! the callbacks of the parts inside it have been called: each node's
//! before its type's, every section's entries before the file's. Each
//! callback here echoes its part, taking the echoes of the parts inside it,
//! which the reader hands it; when the file's callback has run, its echo is
//! the whole file's. No tree is made. `../echo-common/echo.rs`, which
//! echo-tree shares, says what each part's echo holds, and what the echo
//! cannot reproduce.
//!
//! usage: echo-callbacks FILE.ytcs|FILE.xtcs

use std::process::ExitCode;

use tcsprotocol::graph::handler::{xml, yaml};
use tcsprotocol::ConfigFormat;

#[path = "../../echo-common/echo.rs"]
mod echo;

use echo::{Echoed, FileSaid, NodeSaid, Part, SettingSaid};

/// What a callback makes: the part's echo.
type Made<T> = Result<T, String>;

/// Echoes a node from its parts, which the two languages' readers give
/// with the same names.
macro_rules! node_echo {
    ($format:expr, $parts:expr) => {{
        let parts = $parts;
        let said = NodeSaid {
            section: parts.section,
            name: &parts.name,
            group: parts.group.as_deref(),
            attributes: parts
                .attributes
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect(),
            listed: parts
                .listed
                .iter()
                .map(|(key, entries)| {
                    (key.as_str(), entries.iter().map(String::as_str).collect())
                })
                .collect(),
            world_out: &parts.world_out,
            moc_out: &parts.moc_out,
            world_in: &parts.world_in,
            moc_in: &parts.moc_in,
        };
        Ok(Echoed {
            part: parts.part.as_ref().map(|part| Part {
                manufacturer: part.manufacturer.clone(),
                part: part.part.clone(),
                datasheet: parts.datasheet.clone(),
            }),
            text: echo::node($format, &said),
        })
    }};
}

/// The handler that echoes a YAML file.
struct YamlEcho;

impl yaml::Handler for YamlEcho {
    type Include = String;
    type Exports = String;
    type Setting = (String, String);
    type Group = String;
    type Node = Echoed;
    type Typed = String;
    type Command = String;
    type Placed = String;
    type Aside = String;
    type Editor = String;
    type File = String;

    /// Echoes an entry of `include`.
    fn include(&mut self, parts: yaml::IncludeParts) -> Made<String> {
        Ok(echo::include(
            ConfigFormat::Yaml,
            &parts.subdiagram,
            &parts.path,
        ))
    }

    /// Echoes the `exports` section.
    fn exports(&mut self, parts: yaml::ExportsParts) -> Made<String> {
        Ok(echo::exports(
            ConfigFormat::Yaml,
            [
                &parts.world_in,
                &parts.world_out,
                &parts.moc_in,
                &parts.moc_out,
            ],
        ))
    }

    /// Echoes an entry of `tcspecial`, kept with its name, by which the
    /// file's callback puts the entries in order.
    fn setting(&mut self, parts: yaml::SettingParts) -> Made<(String, String)> {
        let said = match &parts.value {
            yaml::Setting::Scalar(value) => SettingSaid::Value(value.as_str()),
            yaml::Setting::Mapping(values) => SettingSaid::Mapping(
                values
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_str()))
                    .collect(),
            ),
        };
        let text = echo::setting(ConfigFormat::Yaml, &parts.key, &said);
        Ok((parts.key, text))
    }

    /// Echoes an entry of `device_groups`.
    fn group(&mut self, parts: yaml::GroupParts) -> Made<String> {
        Ok(echo::group(
            ConfigFormat::Yaml,
            &parts.name,
            &parts.polling_interval,
        ))
    }

    /// Echoes a node, keeping its maker and part for its type's callback.
    fn node(&mut self, parts: yaml::NodeParts) -> Made<Echoed> {
        node_echo!(ConfigFormat::Yaml, &parts)
    }

    /// Echoes a type and the nodes the reader hands it.
    fn typed(&mut self, parts: yaml::TypedParts<Self>) -> Made<String> {
        Ok(echo::typed(
            ConfigFormat::Yaml,
            &parts.node_type,
            &parts.nodes,
        ))
    }

    /// Echoes an entry of `commands`.
    fn command(&mut self, parts: yaml::CommandParts) -> Made<String> {
        Ok(echo::command(ConfigFormat::Yaml, &parts.from, &parts.sets))
    }

    /// Echoes an entry of the editor's `nodes`.
    fn placed(&mut self, parts: yaml::PlacedParts) -> Made<String> {
        Ok(echo::placed(
            ConfigFormat::Yaml,
            &parts.node,
            parts.x,
            parts.y,
        ))
    }

    /// Echoes an entry of the editor's `set-aside`.
    fn aside(&mut self, parts: yaml::AsideParts) -> Made<String> {
        Ok(echo::aside(ConfigFormat::Yaml, &parts.node, &parts.concern))
    }

    /// Echoes the editor's section from its entries' echoes.
    fn editor(&mut self, parts: yaml::EditorParts<Self>) -> Made<String> {
        Ok(echo::editor(
            ConfigFormat::Yaml,
            &parts.nodes,
            &parts.set_aside,
        ))
    }

    /// Echoes the whole file from its sections' echoes.
    fn file(&mut self, parts: yaml::FileParts<Self>) -> Made<String> {
        Ok(echo::file(
            ConfigFormat::Yaml,
            FileSaid {
                xml_schema_namespace: None,
                xml_schema_location: None,
                description: parts.description,
                include: parts.include,
                exports: parts.exports,
                tcspecial: parts.tcspecial,
                device_groups: parts.device_groups,
                gateways: parts.gateways,
                vehicle: parts.vehicle,
                devices: parts.devices,
                commands: parts.commands,
                editor: parts.editor,
            },
        ))
    }
}

/// The handler that echoes an XML file.
struct XmlEcho;

impl xml::Handler for XmlEcho {
    type Include = String;
    type Exports = String;
    type Setting = (String, String);
    type Group = String;
    type Node = Echoed;
    type Typed = String;
    type Command = String;
    type Placed = String;
    type Aside = String;
    type Editor = String;
    type File = String;

    /// Echoes an `<include>`.
    fn include(&mut self, parts: xml::IncludeParts) -> Made<String> {
        Ok(echo::include(ConfigFormat::Xml, &parts.name, &parts.path))
    }

    /// Echoes `<exports>`.
    fn exports(&mut self, parts: xml::ExportsParts) -> Made<String> {
        Ok(echo::exports(
            ConfigFormat::Xml,
            [
                &parts.world_in,
                &parts.world_out,
                &parts.moc_in,
                &parts.moc_out,
            ],
        ))
    }

    /// Echoes an element of `<tcspecial>`, kept with its name, by which
    /// the file's callback puts the elements in order.
    fn setting(&mut self, parts: xml::SettingParts) -> Made<(String, String)> {
        let said = match &parts.value {
            xml::Setting::Text(value) => SettingSaid::Value(value.as_str()),
            xml::Setting::Elements(values) => SettingSaid::Mapping(
                values
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_str()))
                    .collect(),
            ),
        };
        let text = echo::setting(ConfigFormat::Xml, &parts.element, &said);
        Ok((parts.element, text))
    }

    /// Echoes a `<device_groups>`.
    fn group(&mut self, parts: xml::GroupParts) -> Made<String> {
        Ok(echo::group(
            ConfigFormat::Xml,
            &parts.name,
            &parts.polling_interval,
        ))
    }

    /// Echoes a node, keeping its maker and part for its type's callback.
    fn node(&mut self, parts: xml::NodeParts) -> Made<Echoed> {
        node_echo!(ConfigFormat::Xml, &parts)
    }

    /// Echoes a `<type>` and the nodes the reader hands it.
    fn typed(&mut self, parts: xml::TypedParts<Self>) -> Made<String> {
        Ok(echo::typed(ConfigFormat::Xml, &parts.name, &parts.nodes))
    }

    /// Echoes a `<commands>`.
    fn command(&mut self, parts: xml::CommandParts) -> Made<String> {
        Ok(echo::command(ConfigFormat::Xml, &parts.from, &parts.sets))
    }

    /// Echoes a `<node>` of the editor's `<nodes>`.
    fn placed(&mut self, parts: xml::PlacedParts) -> Made<String> {
        Ok(echo::placed(
            ConfigFormat::Xml,
            &parts.name,
            parts.x,
            parts.y,
        ))
    }

    /// Echoes a `<node>` of the editor's `<set-aside>`.
    fn aside(&mut self, parts: xml::AsideParts) -> Made<String> {
        Ok(echo::aside(ConfigFormat::Xml, &parts.name, &parts.concern))
    }

    /// Echoes `<tcs-cfge>` from its entries' echoes.
    fn editor(&mut self, parts: xml::EditorParts<Self>) -> Made<String> {
        Ok(echo::editor(
            ConfigFormat::Xml,
            &parts.nodes,
            &parts.set_aside,
        ))
    }

    /// Echoes the whole file from its sections' echoes.
    fn file(&mut self, parts: xml::FileParts<Self>) -> Made<String> {
        Ok(echo::file(
            ConfigFormat::Xml,
            FileSaid {
                xml_schema_namespace: parts.xml_schema_namespace,
                xml_schema_location: parts.xml_schema_location,
                description: parts.description,
                include: parts.include,
                exports: parts.exports,
                tcspecial: parts.tcspecial,
                device_groups: parts.device_groups,
                gateways: parts.gateways,
                vehicle: parts.vehicle,
                devices: parts.devices,
                commands: parts.commands,
                editor: parts.editor,
            },
        ))
    }
}

/// Reads a file through the handler for its language, which echoes each
/// part as it is read.
///
/// # Arguments
///
/// * `format` - The file's language.
/// * `input`  - The file's text.
///
/// # Returns
///
/// The echo.
///
/// # Errors
///
/// Why the file is refused, with where in it.
fn echo_file(format: ConfigFormat, input: &str) -> Result<String, String> {
    match format {
        ConfigFormat::Yaml => yaml::parse(input, &mut YamlEcho),
        ConfigFormat::Xml => xml::parse(input, &mut XmlEcho),
    }
    .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    echo::main("echo-callbacks", echo_file)
}
