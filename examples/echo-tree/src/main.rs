//! echo-tree: reads a whole configuration file into the tree tcsprotocol
//! makes of it, then echoes it by walking the tree, and checks that the
//! echo matches the file.
//!
//! `tcsprotocol::graph::handler::parse` reads the file, YAML or XML, and
//! gives a `GraphFile` holding everything it says. Nothing is echoed while
//! it reads; the walk afterwards echoes each part from the tree, from the
//! top down. `../echo-common/echo.rs`, which echo-callbacks shares, says
//! what each part's echo holds, and what the echo cannot reproduce.
//!
//! usage: echo-tree FILE.ytcs|FILE.xtcs

use std::process::ExitCode;

use tcsprotocol::graph::grouped::Typed;
use tcsprotocol::graph::parameters::Parameter;
use tcsprotocol::graph::{entries, handler, recorded, NodeFile, LISTED};
use tcsprotocol::graph::{GraphFile, Section};
use tcsprotocol::ConfigFormat;

#[path = "../../echo-common/echo.rs"]
mod echo;

use echo::{Echoed, FileSaid, NodeSaid, Part, SettingSaid};

/// Echoes a node from the tree.
///
/// The tree holds a node's lists among its attributes, each list's entries
/// joined into one value; the attributes tcsprotocol lists, `LISTED` and
/// the record lists, are taken apart again here. It holds too, for a
/// computation that names its inputs, such as a vote or a consolidator,
/// an `inputs` attribute made of its `world-in` names, which the file
/// gave as its `world-in`; the reader refuses `inputs` written in a file,
/// so the tree's is always made, and is left out.
///
/// # Arguments
///
/// * `format`  - The language to echo in.
/// * `section` - The section the node is in.
/// * `node`    - The node.
///
/// # Returns
///
/// The node's echo, and its maker and part.
fn node(format: ConfigFormat, section: Section, node: &NodeFile) -> Echoed {
    let mut attributes = Vec::new();
    let mut listed = Vec::new();
    for (key, value) in &node.node.attributes {
        if key == "inputs" {
            continue;
        }
        if LISTED.contains(&key.as_str()) || recorded(key).is_some() {
            listed.push((key.as_str(), entries(value.as_str())));
        } else {
            attributes.push((key.as_str(), value.as_str()));
        }
    }
    let said = NodeSaid {
        section,
        name: &node.node.name,
        group: node.node.group.as_deref(),
        attributes,
        listed,
        world_out: &node.world_out,
        moc_out: &node.moc_out,
        world_in: &node.world_in,
        moc_in: &node.moc_in,
    };
    Echoed {
        part: node.part.as_ref().map(|part| Part {
            manufacturer: part.manufacturer.clone(),
            part: part.part.clone(),
            datasheet: node.datasheet.clone(),
        }),
        text: echo::node(format, &said),
    }
}

/// Echoes each type of a node section from the tree.
///
/// # Arguments
///
/// * `format`  - The language to echo in.
/// * `section` - The section.
/// * `types`   - Its types, each with its nodes.
///
/// # Returns
///
/// Each type's echo.
fn section(
    format: ConfigFormat,
    section: Section,
    types: &[Typed],
) -> Vec<String> {
    types
        .iter()
        .map(|typed| {
            let nodes: Vec<Echoed> = typed
                .nodes
                .iter()
                .map(|one| node(format, section, one))
                .collect();
            echo::typed(format, &typed.node_type, &nodes)
        })
        .collect()
}

/// Echoes the whole tree.
///
/// # Arguments
///
/// * `format` - The language to echo in.
/// * `file`   - The tree.
///
/// # Returns
///
/// The echo.
fn walk(format: ConfigFormat, file: &GraphFile) -> String {
    let tcspecial = file.tcspecial.as_ref().map(|entries| {
        entries
            .iter()
            .map(|(key, value)| {
                let said = match value {
                    Parameter::Value(value) => {
                        SettingSaid::Value(value.as_str())
                    }
                    Parameter::Group(values) => SettingSaid::Mapping(
                        values
                            .iter()
                            .map(|(name, value)| {
                                (name.as_str(), value.as_str())
                            })
                            .collect(),
                    ),
                };
                (key.clone(), echo::setting(format, key, &said))
            })
            .collect()
    });
    let editor = file.tcs_cfge.as_ref().map(|editor| {
        let nodes: Vec<String> = editor
            .nodes
            .iter()
            .map(|p| echo::placed(format, &p.name, p.x, p.y))
            .collect();
        let set_aside: Vec<String> = editor
            .set_aside
            .iter()
            .map(|a| echo::aside(format, &a.node, &a.concern))
            .collect();
        echo::editor(format, &nodes, &set_aside)
    });
    echo::file(
        format,
        FileSaid {
            xml_schema_namespace: file.xml_schema_namespace.clone(),
            xml_schema_location: file.xml_schema_location.clone(),
            description: file.description.clone(),
            include: file
                .include
                .iter()
                .map(|i| echo::include(format, &i.name, &i.path))
                .collect(),
            exports: file.exports.as_ref().map(|e| {
                echo::exports(
                    format,
                    [&e.world_in, &e.world_out, &e.moc_in, &e.moc_out],
                )
            }),
            tcspecial,
            device_groups: file
                .device_groups
                .iter()
                .map(|g| echo::group(format, &g.name, &g.polling_interval))
                .collect(),
            gateways: section(format, Section::Gateway, &file.gateways),
            vehicle: section(format, Section::Vehicle, &file.vehicle),
            devices: section(format, Section::Devices, &file.devices),
            commands: file
                .commands
                .iter()
                .map(|c| echo::command(format, &c.from, &c.sets))
                .collect(),
            editor,
        },
    )
}

/// Reads a file into the tree, then echoes it by walking the tree.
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
    let file = handler::parse(format, input).map_err(|e| e.to_string())?;
    Ok(walk(format, &file))
}

fn main() -> ExitCode {
    echo::main("echo-tree", echo_file)
}
