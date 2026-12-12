//! What the two echo examples, echo-callbacks and echo-tree, share: the
//! text each part of a configuration is echoed as, in YAML and in XML, and
//! the check that the echo matches the file it was read from. Each
//! example's Rust program includes this file as its module `echo`, with
//! `#[path]`, so that there is one copy of it. `c/echo.c` and
//! `python/echo.py` are its C and Python forms, and every language's echo
//! of a file is the same, byte for byte.
//!
//! Each part is echoed at the left margin, and the part that holds it
//! indents it: echo-callbacks echoes a part in its callback and hands the
//! text to its holder's, and echo-tree walks the tree tcsprotocol made and
//! echoes each part as it comes to it.
//!
//! What the reader keeps of a file is what the file says: each section,
//! each node's name, type, maker and part, its attributes and their values,
//! its lists and its links. The rest the echo writes in one fixed way, and
//! the samples, `samples/echo-sample.ytcs` and `samples/echo-sample.xtcs`,
//! are written that way too, so that the comparison is exact:
//!
//! - the sections in the order a configuration lists them: description,
//!   include, exports, tcspecial, device_groups, gateways, vehicle,
//!   devices, commands, tcs-cfge;
//! - the entries of `tcspecial`, and the values under each, in the order of
//!   their names, as tcsprotocol keeps them;
//! - a node's name first, then its attributes, its group and its lists in
//!   the order of their names, then its links: world-out, moc-out,
//!   world-in, moc-in;
//! - in YAML, two spaces of indentation, a blank line between sections,
//!   sequences of names in brackets, `[a, b]`, entries of include,
//!   commands, records and the editor's in braces, and every value in
//!   double quotes but names: a node's, its type's, maker's and part's,
//!   the names in a link or in exports, and the editor's x and y;
//! - in XML, the XML declaration, `<configuration>`'s attributes each on a
//!   line of its own, four spaces of indentation, an element with only
//!   text on one line, an element with nothing in it as `<a/>`, and `&`,
//!   `<` and `>` escaped, with `"` too in an attribute.
//!
//! Comments are not kept, so they are taken out of the input before it is
//! compared with the echo: that is the one thing the comparison leaves
//! out.

use std::path::Path;
use std::process::ExitCode;

use tcsprotocol::graph::Section;
use tcsprotocol::ConfigFormat;

/// The indentation of one level of YAML.
const YAML_INDENT: usize = 2;

/// The indentation of one level of XML.
const XML_INDENT: usize = 4;

/// The XML declaration that starts an XML echo: the reader does not keep
/// the input's.
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

/// The maker and part a hardware node is written under, and the datasheet
/// the part's entry gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The maker's name: `ti`, or `unknown`.
    pub manufacturer: String,
    /// The part number: `ina226`, or `unk-1`.
    pub part: String,
    /// The datasheet's address, where the part's entry gives one.
    pub datasheet: Option<String>,
}

/// A node echoed, with the maker and part it is written under, which its
/// type's echo writes once for every run of nodes under the same part.
pub struct Echoed {
    /// Its maker and part, for a hardware node.
    pub part: Option<Part>,
    /// Its echo, at the left margin.
    pub text: String,
}

/// What a node says, as either example has it.
pub struct NodeSaid<'a> {
    /// The section it is in, which names the word its name is under.
    pub section: Section,
    /// Its name.
    pub name: &'a str,
    /// Its group, where it is in one.
    pub group: Option<&'a str>,
    /// Its attributes, each with its value as written.
    pub attributes: Vec<(&'a str, &'a str)>,
    /// Each attribute written as a list -- a record list among them --
    /// with its entries in order.
    pub listed: Vec<(&'a str, Vec<&'a str>)>,
    /// The `world-out` links: `node.name` each.
    pub world_out: &'a [String],
    /// The `moc-out` links.
    pub moc_out: &'a [String],
    /// The `world-in` names.
    pub world_in: &'a [String],
    /// The `moc-in` names.
    pub moc_in: &'a [String],
}

/// What an entry of the `tcspecial` section holds.
pub enum SettingSaid<'a> {
    /// A value.
    Value(&'a str),
    /// Values under names.
    Mapping(Vec<(&'a str, &'a str)>),
}

/// The whole file, each part of it already echoed.
#[derive(Default)]
pub struct FileSaid {
    /// The XML's `xmlns:xsi`; none in YAML.
    pub xml_schema_namespace: Option<String>,
    /// The XML's `xsi:noNamespaceSchemaLocation`; none in YAML.
    pub xml_schema_location: Option<String>,
    /// The description.
    pub description: Option<String>,
    /// Each include, echoed.
    pub include: Vec<String>,
    /// The exports, echoed, where the file has them.
    pub exports: Option<String>,
    /// Each entry of `tcspecial`, its name and its echo, where the file
    /// has the section.
    pub tcspecial: Option<Vec<(String, String)>>,
    /// Each device group, echoed.
    pub device_groups: Vec<String>,
    /// Each type of `gateways`, echoed.
    pub gateways: Vec<String>,
    /// Each type of `vehicle`, echoed.
    pub vehicle: Vec<String>,
    /// Each type of `devices`, echoed.
    pub devices: Vec<String>,
    /// Each command binding, echoed.
    pub commands: Vec<String>,
    /// The editor's section, echoed, where the file has it.
    pub editor: Option<String>,
}

/// Indents every line of a text but the empty ones.
///
/// # Arguments
///
/// * `text`   - The text, each line ending in a newline.
/// * `spaces` - How many spaces to put before each line.
///
/// # Returns
///
/// The text, indented.
fn indent(text: &str, spaces: usize) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line != "\n" {
            out.extend(std::iter::repeat_n(' ', spaces));
        }
        out.push_str(line);
    }
    out
}

/// Writes a YAML value in double quotes.
///
/// # Arguments
///
/// * `value` - The value.
///
/// # Returns
///
/// It, quoted, with `\`, `"`, a newline and a tab escaped.
fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Escapes text for XML.
///
/// # Arguments
///
/// * `text`      - The text.
/// * `attribute` - Whether it is an attribute's value, which escapes `"`
///                 too.
///
/// # Returns
///
/// The text, escaped.
fn escaped(text: &str, attribute: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// Writes an XML element that holds only text, on a line of its own.
///
/// # Arguments
///
/// * `name` - The element's name.
/// * `text` - Its text.
///
/// # Returns
///
/// The element.
fn element(name: &str, text: &str) -> String {
    format!("<{name}>{}</{name}>\n", escaped(text, false))
}

/// Writes an XML element that holds other elements.
///
/// # Arguments
///
/// * `start` - The start tag's insides: the name, and any attributes.
/// * `name`  - The name, for the end tag.
/// * `inner` - What it holds, at the left margin; none makes `<a/>`.
///
/// # Returns
///
/// The element.
fn holding(start: &str, name: &str, inner: &str) -> String {
    if inner.is_empty() {
        format!("<{start}/>\n")
    } else {
        format!("<{start}>\n{}</{name}>\n", indent(inner, XML_INDENT))
    }
}

/// Writes a YAML sequence of names in brackets.
///
/// # Arguments
///
/// * `names` - The names.
///
/// # Returns
///
/// `[a, b]`.
fn names<S: AsRef<str>>(names: &[S]) -> String {
    let each: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    format!("[{}]", each.join(", "))
}

/// Takes a record, as a node holds it, apart into its fields:
/// `register=0x00 bytes=2` into each name and value.
///
/// # Arguments
///
/// * `record` - The record's text.
///
/// # Returns
///
/// Each field's name and value, in the order written.
fn fields(record: &str) -> Vec<(&str, &str)> {
    tcsprotocol::graph::record_fields(record)
}

/// Echoes an entry of `include`.
///
/// # Arguments
///
/// * `format`     - The language to echo in.
/// * `subdiagram` - The subdiagram's name.
/// * `path`       - The file it is read from.
///
/// # Returns
///
/// The echo.
pub fn include(format: ConfigFormat, subdiagram: &str, path: &str) -> String {
    match format {
        ConfigFormat::Yaml => format!(
            "- {{ subdiagram: {}, path: {} }}\n",
            quoted(subdiagram),
            quoted(path)
        ),
        ConfigFormat::Xml => format!(
            "<include name=\"{}\" path=\"{}\"/>\n",
            escaped(subdiagram, true),
            escaped(path, true)
        ),
    }
}

/// Echoes the `exports` section, its terminals in the order a node's
/// sinks and sources are named: world-in, world-out, moc-in, moc-out.
///
/// # Arguments
///
/// * `format`    - The language to echo in.
/// * `terminals` - The names under each terminal, in that order.
///
/// # Returns
///
/// The echo.
pub fn exports(format: ConfigFormat, terminals: [&[String]; 4]) -> String {
    let words = ["world-in", "world-out", "moc-in", "moc-out"];
    let mut inner = String::new();
    for (word, listed) in words.iter().zip(terminals) {
        match format {
            ConfigFormat::Yaml if !listed.is_empty() => {
                inner += &format!("{word}: {}\n", names(listed));
            }
            ConfigFormat::Yaml => {}
            ConfigFormat::Xml => {
                for name in listed {
                    inner += &element(word, name);
                }
            }
        }
    }
    match format {
        ConfigFormat::Yaml => {
            format!("exports:\n{}", indent(&inner, YAML_INDENT))
        }
        ConfigFormat::Xml => holding("exports", "exports", &inner),
    }
}

/// Echoes an entry of the `tcspecial` section.
///
/// # Arguments
///
/// * `format` - The language to echo in.
/// * `key`    - Its name.
/// * `said`   - What it holds.
///
/// # Returns
///
/// The echo.
pub fn setting(format: ConfigFormat, key: &str, said: &SettingSaid) -> String {
    match said {
        SettingSaid::Value(value) => match format {
            ConfigFormat::Yaml => format!("{key}: {}\n", quoted(value)),
            ConfigFormat::Xml => element(key, value),
        },
        SettingSaid::Mapping(values) => {
            let mut values = values.clone();
            values.sort();
            let mut inner = String::new();
            for (name, value) in values {
                inner += &match format {
                    ConfigFormat::Yaml => {
                        format!("{name}: {}\n", quoted(value))
                    }
                    ConfigFormat::Xml => element(name, value),
                };
            }
            match format {
                ConfigFormat::Yaml => {
                    format!("{key}:\n{}", indent(&inner, YAML_INDENT))
                }
                ConfigFormat::Xml => holding(key, key, &inner),
            }
        }
    }
}

/// Echoes an entry of `device_groups`.
///
/// # Arguments
///
/// * `format`   - The language to echo in.
/// * `name`     - The group's name.
/// * `interval` - Its interval, as written.
///
/// # Returns
///
/// The echo.
pub fn group(format: ConfigFormat, name: &str, interval: &str) -> String {
    match format {
        ConfigFormat::Yaml => format!(
            "- name: {}\n  polling_interval: {}\n",
            quoted(name),
            quoted(interval)
        ),
        ConfigFormat::Xml => holding(
            "device_groups",
            "device_groups",
            &(element("name", name) + &element("polling_interval", interval)),
        ),
    }
}

/// Echoes a node, at the left margin: its maker and part, if it has them,
/// are its type's to write.
///
/// # Arguments
///
/// * `format` - The language to echo in.
/// * `said`   - What the node says.
///
/// # Returns
///
/// The echo.
pub fn node(format: ConfigFormat, said: &NodeSaid) -> String {
    let word = said.section.node_word();
    // The attributes, the group and the lists, in the order of their
    // names: each echoed as the language writes it.
    let mut named: Vec<(&str, String)> = Vec::new();
    for (key, value) in said
        .attributes
        .iter()
        .copied()
        .chain(said.group.map(|group| ("group", group)))
    {
        named.push((
            key,
            match format {
                ConfigFormat::Yaml => format!("{key}: {}\n", quoted(value)),
                ConfigFormat::Xml => element(key, value),
            },
        ));
    }
    for (key, entries) in &said.listed {
        let text = if tcsprotocol::graph::recorded(key).is_some() {
            record_list(format, key, entries)
        } else {
            match format {
                ConfigFormat::Yaml => {
                    let each: Vec<String> =
                        entries.iter().map(|e| quoted(e)).collect();
                    format!("{key}: [{}]\n", each.join(", "))
                }
                ConfigFormat::Xml => {
                    entries.iter().map(|e| element(key, e)).collect()
                }
            }
        };
        named.push((key, text));
    }
    named.sort_by(|a, b| a.0.cmp(b.0));
    let mut inner: String = named.into_iter().map(|(_, text)| text).collect();
    for (word, links) in [
        ("world-out", said.world_out),
        ("moc-out", said.moc_out),
        ("world-in", said.world_in),
        ("moc-in", said.moc_in),
    ] {
        match format {
            ConfigFormat::Yaml if !links.is_empty() => {
                inner += &format!("{word}: {}\n", names(links));
            }
            ConfigFormat::Yaml => {}
            ConfigFormat::Xml => {
                for link in links {
                    inner += &element(word, link);
                }
            }
        }
    }
    match format {
        ConfigFormat::Yaml => {
            format!("- {word}: {}\n{}", said.name, indent(&inner, YAML_INDENT))
        }
        ConfigFormat::Xml => holding(
            &format!("{word} name=\"{}\"", escaped(said.name, true)),
            word,
            &inner,
        ),
    }
}

/// Echoes a record list: `setup`, each record with its fields.
///
/// # Arguments
///
/// * `format`  - The language to echo in.
/// * `key`     - The attribute.
/// * `records` - Each record, as a node holds it.
///
/// # Returns
///
/// The echo.
fn record_list(format: ConfigFormat, key: &str, records: &[&str]) -> String {
    let mut out = String::new();
    match format {
        ConfigFormat::Yaml => {
            out += &format!("{key}:\n");
            for record in records {
                let each: Vec<String> = fields(record)
                    .into_iter()
                    .map(|(name, value)| format!("{name}: {}", quoted(value)))
                    .collect();
                out += &format!("  - {{ {} }}\n", each.join(", "));
            }
        }
        ConfigFormat::Xml => {
            for record in records {
                let inner: String = fields(record)
                    .into_iter()
                    .map(|(name, value)| element(name, value))
                    .collect();
                out += &holding(key, key, &inner);
            }
        }
    }
    out
}

/// Echoes an entry of a node section: a type and its nodes, each run of
/// nodes under one maker and part written under them once.
///
/// # Arguments
///
/// * `format`    - The language to echo in.
/// * `node_type` - The type.
/// * `nodes`     - Each node, echoed, in the order written.
///
/// # Returns
///
/// The echo.
pub fn typed(
    format: ConfigFormat,
    node_type: &str,
    nodes: &[Echoed],
) -> String {
    let mut inner = String::new();
    let mut at = 0;
    while at < nodes.len() {
        let Some(part) = &nodes[at].part else {
            inner += &nodes[at].text;
            at += 1;
            continue;
        };
        let mut run = String::new();
        if let (ConfigFormat::Yaml, Some(datasheet)) = (format, &part.datasheet)
        {
            run += &format!("- datasheet: {}\n", quoted(datasheet));
        }
        while at < nodes.len() && nodes[at].part.as_ref() == Some(part) {
            run += &nodes[at].text;
            at += 1;
        }
        inner += &match format {
            ConfigFormat::Yaml => format!(
                "- manufacturer {}:\n{}",
                part.manufacturer,
                indent(
                    &format!(
                        "- part {}:\n{}",
                        part.part,
                        indent(&run, 2 * YAML_INDENT)
                    ),
                    2 * YAML_INDENT
                )
            ),
            ConfigFormat::Xml => {
                let datasheet = part.datasheet.as_ref().map_or(
                    String::new(),
                    |datasheet| {
                        format!(" datasheet=\"{}\"", escaped(datasheet, true))
                    },
                );
                holding(
                    &format!(
                        "manufacturer name=\"{}\"",
                        escaped(&part.manufacturer, true)
                    ),
                    "manufacturer",
                    &holding(
                        &format!(
                            "part name=\"{}\"{datasheet}",
                            escaped(&part.part, true)
                        ),
                        "part",
                        &run,
                    ),
                )
            }
        };
    }
    match format {
        ConfigFormat::Yaml => {
            format!("- type {node_type}:\n{}", indent(&inner, 2 * YAML_INDENT))
        }
        ConfigFormat::Xml => holding(
            &format!("type name=\"{}\"", escaped(node_type, true)),
            "type",
            &inner,
        ),
    }
}

/// Echoes an entry of `commands`.
///
/// # Arguments
///
/// * `format` - The language to echo in.
/// * `from`   - The gateway node the command arrives on.
/// * `sets`   - What it sets: `node.attribute`.
///
/// # Returns
///
/// The echo.
pub fn command(format: ConfigFormat, from: &str, sets: &str) -> String {
    match format {
        ConfigFormat::Yaml => {
            format!("- {{ from: {}, sets: {} }}\n", quoted(from), quoted(sets))
        }
        ConfigFormat::Xml => holding(
            "commands",
            "commands",
            &(element("from", from) + &element("sets", sets)),
        ),
    }
}

/// Echoes an entry of the editor's `nodes`.
///
/// # Arguments
///
/// * `format` - The language to echo in.
/// * `node`   - The node it is about.
/// * `x`      - Across.
/// * `y`      - Down.
///
/// # Returns
///
/// The echo.
pub fn placed(format: ConfigFormat, node: &str, x: i32, y: i32) -> String {
    match format {
        ConfigFormat::Yaml => {
            format!("- {{ node: {}, x: {x}, y: {y} }}\n", quoted(node))
        }
        ConfigFormat::Xml => format!(
            "<node name=\"{}\" x=\"{x}\" y=\"{y}\"/>\n",
            escaped(node, true)
        ),
    }
}

/// Echoes an entry of the editor's `set-aside`.
///
/// # Arguments
///
/// * `format`  - The language to echo in.
/// * `node`    - The node it is about.
/// * `concern` - The concern set aside.
///
/// # Returns
///
/// The echo.
pub fn aside(format: ConfigFormat, node: &str, concern: &str) -> String {
    match format {
        ConfigFormat::Yaml => format!(
            "- {{ node: {}, concern: {} }}\n",
            quoted(node),
            quoted(concern)
        ),
        ConfigFormat::Xml => format!(
            "<node name=\"{}\" concern=\"{}\"/>\n",
            escaped(node, true),
            escaped(concern, true)
        ),
    }
}

/// Echoes the editor's `tcs-cfge` section.
///
/// # Arguments
///
/// * `format`    - The language to echo in.
/// * `nodes`     - Each entry of `nodes`, echoed.
/// * `set_aside` - Each entry of `set-aside`, echoed.
///
/// # Returns
///
/// The echo.
pub fn editor(
    format: ConfigFormat,
    nodes: &[String],
    set_aside: &[String],
) -> String {
    let mut inner = String::new();
    for (name, entries) in [("nodes", nodes), ("set-aside", set_aside)] {
        if entries.is_empty() {
            continue;
        }
        inner += &list(format, name, entries);
    }
    match format {
        ConfigFormat::Yaml => {
            format!("tcs-cfge:\n{}", indent(&inner, YAML_INDENT))
        }
        ConfigFormat::Xml => holding("tcs-cfge", "tcs-cfge", &inner),
    }
}

/// Writes a list of entries under a name: a YAML key with the entries
/// under it, or an XML element holding them.
///
/// # Arguments
///
/// * `format`  - The language to echo in.
/// * `name`    - The name.
/// * `entries` - Each entry, echoed.
///
/// # Returns
///
/// The list.
fn list(format: ConfigFormat, name: &str, entries: &[String]) -> String {
    let inner: String = entries.concat();
    match format {
        ConfigFormat::Yaml => {
            format!("{name}:\n{}", indent(&inner, YAML_INDENT))
        }
        ConfigFormat::Xml => holding(name, name, &inner),
    }
}

/// Echoes the whole file, each section in the order a configuration lists
/// them.
///
/// # Arguments
///
/// * `format` - The language to echo in.
/// * `file`   - Each part of the file, echoed.
///
/// # Returns
///
/// The echo.
pub fn file(format: ConfigFormat, file: FileSaid) -> String {
    let mut sections: Vec<String> = Vec::new();
    if let Some(description) = &file.description {
        sections.push(match format {
            ConfigFormat::Yaml => {
                format!("description: {}\n", quoted(description))
            }
            ConfigFormat::Xml => element("description", description),
        });
    }
    // In XML each include, device group and command is an element of its
    // own; in YAML each is an entry of its section's sequence.
    let each = |name: &str, entries: &[String]| -> Option<String> {
        if entries.is_empty() {
            None
        } else {
            Some(match format {
                ConfigFormat::Yaml => list(format, name, entries),
                ConfigFormat::Xml => entries.concat(),
            })
        }
    };
    sections.extend(each("include", &file.include));
    sections.extend(file.exports);
    if let Some(mut entries) = file.tcspecial {
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let texts: Vec<String> =
            entries.into_iter().map(|(_, text)| text).collect();
        sections.push(list(format, "tcspecial", &texts));
    }
    sections.extend(each("device_groups", &file.device_groups));
    for (name, types) in [
        ("gateways", &file.gateways),
        ("vehicle", &file.vehicle),
        ("devices", &file.devices),
    ] {
        if !types.is_empty() {
            sections.push(list(format, name, types));
        }
    }
    sections.extend(each("commands", &file.commands));
    sections.extend(file.editor);
    match format {
        ConfigFormat::Yaml => sections.join("\n"),
        ConfigFormat::Xml => {
            let mut start = String::from("configuration");
            for (name, value) in [
                ("xmlns:xsi", &file.xml_schema_namespace),
                ("xsi:noNamespaceSchemaLocation", &file.xml_schema_location),
            ] {
                if let Some(value) = value {
                    start += &format!(
                        "\n{}{name}=\"{}\"",
                        " ".repeat(XML_INDENT),
                        escaped(value, true)
                    );
                }
            }
            format!(
                "{DECLARATION}\n{}",
                holding(&start, "configuration", &sections.concat())
            )
        }
    }
}

/// One line of a file kept for the comparison: its number in the file,
/// counted from one, and its text, without its newline.
pub type Kept = (usize, String);

/// Takes the comments out of a configuration's text, and every line that
/// held nothing but comments: what the reader does not keep, and so what
/// the echo cannot write. Each line kept keeps its number in the file, so
/// that a difference is reported where it is in the file.
///
/// # Arguments
///
/// * `format` - The language the text is in.
/// * `text`   - The text.
///
/// # Returns
///
/// The lines kept, each with its number in the file.
pub fn uncommented(format: ConfigFormat, text: &str) -> Vec<Kept> {
    let mut kept = Vec::new();
    match format {
        // A comment in the samples is a line of its own; one after a
        // value is left in, and so is a difference the check reports.
        ConfigFormat::Yaml => {
            for (at, line) in text.lines().enumerate() {
                if !line.trim_start().starts_with('#') {
                    kept.push((at + 1, line.to_string()));
                }
            }
        }
        ConfigFormat::Xml => {
            let mut line = String::new();
            let mut commented = false;
            let mut number = 1;
            let mut rest = text;
            while !rest.is_empty() {
                if let Some(after) = rest.strip_prefix("<!--") {
                    commented = true;
                    // A comment of several lines makes them one, which
                    // the line it ends on finishes, and is numbered.
                    let end = after.find("-->").map_or(after.len(), |e| e + 3);
                    number += after[..end].matches('\n').count();
                    rest = &after[end..];
                    continue;
                }
                let c = rest.chars().next().expect("text is left");
                rest = &rest[c.len_utf8()..];
                if c == '\n' {
                    if !(commented && line.trim().is_empty()) {
                        kept.push((number, std::mem::take(&mut line)));
                    }
                    line.clear();
                    commented = false;
                    number += 1;
                } else {
                    line.push(c);
                }
            }
            if !line.is_empty() && !(commented && line.trim().is_empty()) {
                kept.push((number, line));
            }
        }
    }
    kept
}

/// Where an echo first differs from the file it was read from.
pub struct Difference<'a> {
    /// The line of the echo, counted from one.
    pub echo_line: usize,
    /// The line of the file, counted from one: one past its last where it
    /// has ended.
    pub file_line: usize,
    /// The echo's line, empty where the echo has ended.
    pub echo: &'a str,
    /// The file's line, empty where the file has ended.
    pub file: &'a str,
}

/// Finds the first line an echo differs from its file on.
///
/// # Arguments
///
/// * `echo` - The echo.
/// * `file` - The file's lines, its comments taken out.
/// * `last` - How many lines the file has.
///
/// # Returns
///
/// Where they differ; none where they are the same.
pub fn first_difference<'a>(
    echo: &'a str,
    file: &'a [Kept],
    last: usize,
) -> Option<Difference<'a>> {
    let mut echoed = echo.lines();
    let mut read = file.iter();
    let mut echo_line = 0;
    loop {
        echo_line += 1;
        match (echoed.next(), read.next()) {
            (None, None) => return None,
            (Some(a), Some((_, b))) if a == b => continue,
            (a, b) => {
                return Some(Difference {
                    echo_line,
                    file_line: b.map_or(last + 1, |(n, _)| *n),
                    echo: a.unwrap_or(""),
                    file: b.map_or("", |(_, t)| t.as_str()),
                });
            }
        }
    }
}

/// Runs an echo example: reads the file the command line names, echoes it,
/// writes the echo to standard output, and checks that it matches the
/// file.
///
/// # Arguments
///
/// * `program` - The program's name, for its messages.
/// * `echo`    - Reads a file's text in its language, and echoes it.
///
/// # Returns
///
/// Success where the echo matches the file; failure, saying where it first
/// differs or why the file could not be echoed, otherwise.
pub fn main(
    program: &str,
    echo: fn(ConfigFormat, &str) -> Result<String, String>,
) -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path] = args.as_slice() else {
        eprintln!(
            "usage: {program} FILE.ytcs|FILE.xtcs\n\
             {program} needs the one configuration file to echo"
        );
        return ExitCode::FAILURE;
    };
    let format = match ConfigFormat::of_file(Path::new(path)) {
        Ok(format) => format,
        Err(e) => {
            eprintln!("{program}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let input = match tcsos::fs::read_to_string(path) {
        Ok(input) => input,
        Err(e) => {
            eprintln!(
                "{program}: {path} cannot be read: {e}: check the path, \
                 and that the file may be read"
            );
            return ExitCode::FAILURE;
        }
    };
    let echoed = match echo(format, &input) {
        Ok(echoed) => echoed,
        Err(e) => {
            eprintln!("{program}: {path}: {e}");
            return ExitCode::FAILURE;
        }
    };
    print!("{echoed}");
    let kept = uncommented(format, &input);
    match first_difference(&echoed, &kept, input.lines().count()) {
        None => ExitCode::SUCCESS,
        Some(d) => {
            eprintln!(
                "{program}: the echo of {path} first differs from it at \
                 line {} of the file, line {} of the echo:\n  \
                 file: {}\n  \
                 echo: {}\n\
                 The echo writes a file in one fixed layout, which \
                 examples/echo-common/echo.rs describes, and leaves out \
                 its comments: write the file in that layout for the two \
                 to match.",
                d.file_line, d.echo_line, d.file, d.echo
            );
            ExitCode::FAILURE
        }
    }
}
