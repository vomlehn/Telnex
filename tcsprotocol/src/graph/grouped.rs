//! How a file writes its nodes: under three sections, and within each by
//! type.
//!
//! A section -- `gateways`, `vehicle` or `devices` -- holds its nodes in
//! groups, one for each type, and a node says its name and what it is told
//! but not its type, which is the group's:
//!
//! ```yaml
//! devices:
//!   - type i2c:
//!       - device: temp_1
//!         address: "0x48"
//! ```
//!
//! ```xml
//! <devices>
//!     <type name="i2c">
//!         <device name="temp_1">
//!             <address>0x48</address>
//!         </device>
//!     </type>
//! </devices>
//! ```
//!
//! A node of the gateways section is a `gateway`, of the vehicle section a
//! `compute` whatever its type, and of the devices section a `device`. The
//! type is said once for every node of it, and a type that is not one of its
//! section's is refused where it is written, so a node cannot be in the wrong
//! section at all.
//!
//! The order of the groups, of the nodes in a group and of the attributes of
//! a node means nothing: a configuration is the same configuration whichever
//! order it is written in. See [`crate::config_digest`], which digests it in
//! one order, and [`crate::graph::telemetry::ids`], which numbers its nodes
//! in that order.
//!
//! The editor's own section is grouped the same way: a node's position is a
//! `node` entry naming it, `- { node: temp_1, x: 34, y: 34 }` in YAML and
//! `<node name="temp_1" x="34" y="34"/>` in XML, and so is a concern set
//! aside.
//!
//! The two languages give the one shape differently -- a YAML section is a
//! list of entries, each a mapping of one key, `type`, a space and the type,
//! whose value is the list of nodes; an XML section is an element of
//! `<type>` elements, each named by an attribute -- so each is read by its
//! own reader: see [`super::handler`]. What is here is what the two share.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;

use super::{section_of, types_in, NodeFile, Placed, Section};
use crate::endpoint_config::Scalar;

/// One type's nodes, as a section groups them.
#[derive(Debug, Clone, PartialEq)]
pub struct Typed {
    /// The type, as the group names it.
    pub node_type: String,
    /// Its nodes, each with this type.
    pub nodes: Vec<NodeFile>,
}

/// Says what is wrong with a type a section names, if anything.
///
/// # Arguments
///
/// * `section` - The section it is written in.
/// * `named`   - The type, as the file wrote it.
///
/// # Returns
///
/// `Ok(())` for one of the section's types.
///
/// # Errors
///
/// A message for an empty type, a type with a space in it, a type of another
/// section, saying which, and a type there is none of, listing the section's.
pub fn type_of_section(section: Section, named: &str) -> Result<(), String> {
    if named.is_empty() {
        return Err(format!(
            "a type in {} names no type: write the type after the word",
            section.name()
        ));
    }
    if named.chars().any(char::is_whitespace) {
        return Err(format!(
            "\"{named}\" is not a type: a type is one word, with no space in \
             it"
        ));
    }
    if types_in(section).contains(&named) {
        return Ok(());
    }
    let belongs = section_of(named);
    if belongs != section && types_in(belongs).contains(&named) {
        return Err(format!(
            "{named} is a type of the {} section, and is written under {} \
             rather than {}",
            belongs.name(),
            belongs.name(),
            section.name()
        ));
    }
    // The null node is gone, and a file written before it went names it:
    // it is told what replaced it, it being the one type a file can name
    // that once was one.
    let was_null = if named == "null" {
        " The null node, which took both streams, is gone: write null-gateway \
         or null-device for a node that drops the one stream it takes, or \
         tee-gateway or tee-device for one that sends it on both ways."
    } else {
        ""
    };
    Err(format!(
        "{named} is not a type of node the {} section holds, which are {}.\
         {was_null}",
        section.name(),
        types_in(section).join(", ")
    ))
}

/// Which language a section is written in, as its shape shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    Yaml,
    Xml,
}

/// Says how a key read from an XML element was written, for a message.
///
/// # Arguments
///
/// * `key` - The key, as quick-xml gives it.
///
/// # Returns
///
/// `the attribute x`, `text` or `<x>`.
fn shown(key: &str) -> String {
    if let Some(attribute) = key.strip_prefix('@') {
        format!("the attribute {attribute}")
    } else if key == "$text" || key == "$value" {
        "text".to_string()
    } else {
        format!("<{key}>")
    }
}

/// Reads where the editor drew each component: the `nodes` of a simulator
/// file's `tcs-cfge` section.
///
/// A simulator file is read with serde, in either language, and its
/// positions are written as a configuration's are; a configuration's own are
/// read by its readers, in [`super::handler`]. The rules the two hold an
/// entry to are stated once, there.
///
/// # Arguments
///
/// * `d` - The deserializer, at the list's value.
///
/// # Returns
///
/// Each node's place.
///
/// # Errors
///
/// An entry that does not name a node and give two whole numbers, and a node
/// placed twice.
pub fn layout<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Vec<Placed>, D::Error> {
    let entries = d.deserialize_any(Entries {
        what: "nodes",
        names: &["x", "y"],
    })?;
    let mut placed = Vec::new();
    for (name, mut said) in entries {
        let mut at = |axis: &str| -> Result<i32, D::Error> {
            let text = said.remove(axis).unwrap_or_default();
            super::handler::coordinate(&name, axis, &text)
                .map_err(de::Error::custom)
        };
        let x = at("x")?;
        let y = at("y")?;
        placed.push(Placed { name, x, y });
    }
    Ok(placed)
}

/// The entries of a list in the editor's section, each naming a node and
/// saying some words about it.
///
/// In YAML a list of mappings, `- { node: temp_1, x: 34, y: 34 }`; in XML an
/// element of `<node>` elements, the same words as attributes,
/// `<node name="temp_1" x="34" y="34"/>`.
struct Entries {
    /// The list's name, for the messages.
    what: &'static str,
    /// The words each entry says beside the node it names, all required.
    names: &'static [&'static str],
}

impl<'de> Visitor<'de> for Entries {
    type Value = Vec<(String, BTreeMap<String, String>)>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "the entries of {}, each naming a node", self.what)
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Vec::new())
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        if v.trim().is_empty() {
            return Ok(Vec::new());
        }
        Err(E::custom(format!(
            "{} holds entries naming nodes, not \"{v}\"",
            self.what
        )))
    }

    /// YAML: a list of mappings.
    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut all = Vec::new();
        while let Some(one) = seq.next_element_seed(Entry {
            what: self.what,
            names: self.names,
            language: Language::Yaml,
        })? {
            once(self.what, &all, &one)?;
            all.push(one);
        }
        Ok(all)
    }

    /// XML: an element of `<node>` elements.
    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let mut all = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            if key != "node" {
                return Err(de::Error::custom(format!(
                    "<{}> holds <node name=\"...\"> elements and nothing \
                     else, and this one has {}",
                    self.what,
                    shown(&key)
                )));
            }
            let one = map.next_value_seed(Entry {
                what: self.what,
                names: self.names,
                language: Language::Xml,
            })?;
            once(self.what, &all, &one)?;
            all.push(one);
        }
        Ok(all)
    }
}

/// Refuses an entry of the editor's section that says again what one before
/// it said.
///
/// # Arguments
///
/// * `what` - The list's name, for the message.
/// * `all`  - The entries read so far.
/// * `one`  - The next.
///
/// # Errors
///
/// A message for a node placed twice, or a concern set aside twice.
fn once<E: de::Error>(
    what: &str,
    all: &[(String, BTreeMap<String, String>)],
    one: &(String, BTreeMap<String, String>),
) -> Result<(), E> {
    let again = all.iter().any(|(name, said)| {
        name == &one.0 && (what == "nodes" || said == &one.1)
    });
    if again {
        return Err(E::custom(super::handler::entry_twice(what, &one.0)));
    }
    Ok(())
}

/// One entry of a list in the editor's section.
struct Entry {
    what: &'static str,
    names: &'static [&'static str],
    language: Language,
}

impl<'de> DeserializeSeed<'de> for Entry {
    type Value = (String, BTreeMap<String, String>);

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Self::Value, D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Entry {
    type Value = (String, BTreeMap<String, String>);

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "an entry of {} naming a node", self.what)
    }

    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> Result<Self::Value, A::Error> {
        let name_key = match self.language {
            Language::Yaml => "node",
            Language::Xml => "@name",
        };
        let spelled = || match self.language {
            Language::Yaml => format!(
                "`- {{ node: <name>, {} }}`",
                self.names
                    .iter()
                    .map(|n| format!("{n}: ..."))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Language::Xml => format!(
                "<node name=\"...\" {}/>",
                self.names
                    .iter()
                    .map(|n| format!("{n}=\"...\""))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        };
        let mut name: Option<String> = None;
        let mut said: BTreeMap<String, String> = BTreeMap::new();
        while let Some(key) = map.next_key::<String>()? {
            let value = map.next_value::<Scalar>()?.as_str().to_string();
            let word = match self.language {
                Language::Yaml => Some(key.as_str()),
                Language::Xml => key.strip_prefix('@'),
            };
            let fresh = if key == name_key {
                name.replace(value).is_none()
            } else if let Some(word) = word.filter(|w| self.names.contains(w)) {
                said.insert(word.to_string(), value).is_none()
            } else {
                return Err(de::Error::custom(format!(
                    "an entry of {} is written {}, and this one says {}",
                    self.what,
                    spelled(),
                    match self.language {
                        Language::Xml => shown(&key),
                        Language::Yaml => key.clone(),
                    }
                )));
            };
            if !fresh {
                return Err(de::Error::custom(format!(
                    "an entry of {} says {key} twice",
                    self.what
                )));
            }
        }
        let name = name.filter(|n| !n.trim().is_empty()).ok_or_else(|| {
            de::Error::custom(format!(
                "an entry of {} names no node: write it as {}",
                self.what,
                spelled()
            ))
        })?;
        if let Some(missing) =
            self.names.iter().find(|n| !said.contains_key(**n))
        {
            return Err(de::Error::custom(format!(
                "the entry of {} for \"{name}\" says no {missing}: write it \
                 as {}",
                self.what,
                spelled()
            )));
        }
        Ok((name, said))
    }
}

/// Finds the line a node of a name is written on, for a complaint about it.
///
/// A scan and not a parse: the file has been read, and this only points at a
/// node in it. A node is named in YAML by its first key, the word for its
/// section, and in XML by the name attribute of the element that word is.
///
/// # Arguments
///
/// * `path` - The file.
/// * `name` - The node's name.
/// * `nth`  - Which of the nodes of that name, from nought.
///
/// # Returns
///
/// The line, from 1, or `None` where the file cannot be read or the node is
/// not found.
pub fn line_of_node(
    path: &std::path::Path,
    name: &str,
    nth: usize,
) -> Option<usize> {
    let format = crate::ConfigFormat::of_file(path).ok()?;
    let text = crate::encoding::read_text(path, format).ok()?;
    let words = [Section::Gateway, Section::Vehicle, Section::Devices]
        .map(Section::node_word);
    let unquoted =
        |said: &str| said.trim().trim_matches(['"', '\'']).to_string();
    let names = |line: &str| -> bool {
        let line = super::reshaped::uncommented(line);
        words.iter().any(|word| {
            // YAML: `- device: temp_1`, or in a flow mapping.
            let yaml = line
                .split(['{', ',', '}'])
                .filter_map(|part| {
                    let part = part.trim_start().trim_start_matches("- ");
                    part.split_once(':')
                })
                .any(|(key, value)| {
                    unquoted(key) == *word && unquoted(value) == name
                });
            // XML: `<device name="temp_1"`.
            let xml = line.contains(&format!("<{word} name=\"{name}\""));
            yaml || xml
        })
    };
    text.lines()
        .enumerate()
        .filter(|(_, line)| names(line))
        .nth(nth)
        .map(|(at, _)| at + 1)
}

#[cfg(test)]
mod tests {
    use super::super::{Graph, GraphFile};
    use crate::format::ConfigFormat;

    /// Reads a file's text, saying what is refused in it.
    ///
    /// # Arguments
    ///
    /// * `format` - Its language.
    /// * `text`   - The text.
    ///
    /// # Returns
    ///
    /// The file as read, or the refusal as text.
    fn read(format: ConfigFormat, text: &str) -> Result<GraphFile, String> {
        crate::graph::handler::parse(format, text).map_err(|e| e.to_string())
    }

    /// Says that a text is refused, and that the refusal says each of some
    /// words.
    ///
    /// # Arguments
    ///
    /// * `format` - Its language.
    /// * `text`   - The text.
    /// * `words`  - What the refusal must say.
    ///
    /// # Panics
    ///
    /// If the text is read, or the refusal does not say every word.
    fn refused(format: ConfigFormat, text: &str, words: &[&str]) {
        let why = match read(format, text) {
            Ok(file) => panic!("{text}\nwas read: {file:?}"),
            Err(why) => why,
        };
        for word in words {
            assert!(why.contains(word), "{word:?} not in: {why}\n{text}");
        }
    }

    /// The XML of a configuration whose devices section holds this.
    ///
    /// # Arguments
    ///
    /// * `inside` - What `<devices>` holds.
    ///
    /// # Returns
    ///
    /// The text.
    fn xml(inside: &str) -> String {
        format!("<configuration><devices>{inside}</devices></configuration>")
    }

    /// A value is read as written: a space, a tab or a line break around
    /// it is refused, in either language, whether it is an attribute, an
    /// XML attribute, or a destination, rather than trimmed away.
    #[test]
    fn a_value_with_a_space_around_it_is_refused() {
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - device: t\n        \
             address: \" /dev/x\"\n",
            &["address", "\" /dev/x\"", "take it out, as \"/dev/x\""],
        );
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - device: \"t \"\n",
            &["\"t \"", "take it out"],
        );
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - device: t\n        \
             world-out: [\"g.in \"]\n",
            &["a destination", "take it out"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><device name=\"t\">\
                  <address>/dev/x\n</address></device></type>"),
            &["<address>", "\"/dev/x\\n\"", "take it out"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><device name=\" t\"/></type>"),
            &["<device name=...>", "take it out, as \"t\""],
        );
    }

    /// A description is prose, laid out over lines, and is trimmed rather
    /// than refused for the line breaks around it.
    #[test]
    fn a_description_is_trimmed() {
        for (format, text) in [
            (
                ConfigFormat::Yaml,
                "description: |\n  A heater.\n\
                 devices:\n  - type device-file:\n      - device: t\n",
            ),
            (
                ConfigFormat::Xml,
                "<configuration><description>\n  A heater.\n</description>\
                 <devices><type name=\"device-file\"><device name=\"t\"/></type>\
                 </devices></configuration>",
            ),
        ] {
            let file = read(format, text).expect("it reads");
            assert_eq!(file.description.as_deref(), Some("A heater."));
        }
    }

    /// A file in the new shape is read in both languages, the same.
    #[test]
    fn the_new_shape_is_read_alike_in_both_languages() {
        let yaml = read(
            ConfigFormat::Yaml,
            "gateways:\n  - type gateway_radio:\n      - gateway: g\n        \
             address: \"127.0.0.1\"\n\
             devices:\n  - type i2c:\n      - manufacturer ti:\n          \
             - part tmp101:\n              - device: t1\n                \
             address: \"0x48\"\n          - part unk-1:\n              \
             - device: t2\n  \
             - type network:\n      - { device: n, address: \"h:1\" }\n\
             tcs-cfge:\n  nodes:\n    - { node: t1, x: 1, y: 2 }\n  \
             set-aside:\n    - { node: t1, concern: c }\n",
        )
        .expect("YAML");
        let xml = read(
            ConfigFormat::Xml,
            "<configuration><gateways><type name=\"gateway_radio\">\
             <gateway name=\"g\"><address>127.0.0.1</address></gateway>\
             </type></gateways><devices><type name=\"i2c\">\
             <manufacturer name=\"ti\"><part name=\"tmp101\">\
             <device name=\"t1\"><address>0x48</address></device>\
             </part><part name=\"unk-1\"><device name=\"t2\"/></part>\
             </manufacturer></type><type name=\"network\">\
             <device name=\"n\"><address>h:1</address></device></type></devices>\
             <tcs-cfge><nodes><node name=\"t1\" x=\"1\" y=\"2\"/></nodes>\
             <set-aside><node name=\"t1\" concern=\"c\"/></set-aside>\
             </tcs-cfge></configuration>",
        )
        .expect("XML");
        assert_eq!(yaml.gateways, xml.gateways);
        assert_eq!(yaml.devices, xml.devices);
        assert_eq!(yaml.tcs_cfge, xml.tcs_cfge);
        assert_eq!(yaml.devices.len(), 2);
        assert_eq!(yaml.devices[0].node_type, "i2c");
        assert_eq!(yaml.devices[0].nodes[1].node.name, "t2");
        assert_eq!(yaml.devices[0].nodes[1].node.node_type, "i2c");
        // Each hardware node knows the maker and part it is under; a node
        // that is not hardware has none.
        let part = |maker: &str, number: &str| {
            Some(crate::graph::PartOf {
                manufacturer: maker.to_string(),
                part: number.to_string(),
            })
        };
        assert_eq!(yaml.devices[0].nodes[0].part, part("ti", "tmp101"));
        assert_eq!(yaml.devices[0].nodes[1].part, part("ti", "unk-1"));
        assert_eq!(yaml.devices[1].nodes[0].part, None);
    }

    /// A register list is read the same from either language: its records
    /// in the order written, each record's fields in its list's order; and
    /// a record that is not one is refused, saying what one is.
    #[test]
    fn a_register_list_reads_the_same_in_both_languages() {
        let yaml = "devices:\n  - type i2c:\n      - manufacturer ti:\n\
                    \x20         - part ina226:\n\
                    \x20             - device: a\n\
                    \x20               setup:\n\
                    \x20                 - { register: \"0x05\", bytes: 2, \
                    value: \"0x0A00\" }\n\
                    \x20                 - { value: \"0x4127\", bytes: 2, \
                    register: \"0x00\" }\n\
                    \x20               reads:\n\
                    \x20                 - { register: \"0x04\", bytes: 2 }\n\
                    \x20                 - { register: \"0x02\", bytes: 2 }\n";
        let in_xml = xml("<type name=\"i2c\"><manufacturer name=\"ti\">\
             <part name=\"ina226\"><device name=\"a\">\
             <setup><register>0x05</register><bytes>2</bytes>\
             <value>0x0A00</value></setup>\
             <setup><value>0x4127</value><bytes>2</bytes>\
             <register>0x00</register></setup>\
             <reads><register>0x04</register><bytes>2</bytes></reads>\
             <reads><register>0x02</register><bytes>2</bytes></reads>\
             </device></part></manufacturer></type>");
        // In the order written, each record's fields in the list's order.
        for text in [(ConfigFormat::Yaml, yaml), (ConfigFormat::Xml, &in_xml)] {
            let file = read(text.0, text.1).expect("it reads");
            let node = &file.devices[0].nodes[0].node;
            assert_eq!(
                node.attributes["setup"].as_str(),
                "register=0x05 bytes=2 value=0x0A00, \
                 register=0x00 bytes=2 value=0x4127"
            );
            assert_eq!(
                node.attributes["reads"].as_str(),
                "register=0x04 bytes=2, register=0x02 bytes=2"
            );
        }
        let one = |entry: &str| {
            format!(
                "devices:\n  - type i2c:\n      - manufacturer ti:\n\
                 \x20         - part ina226:\n\
                 \x20             - device: a\n\
                 \x20               reads:\n\
                 \x20                 - {entry}\n"
            )
        };
        for (entry, words) in [
            ("{ register: \"0x02\" }", "has no bytes"),
            (
                "{ register: \"0x02\", bytes: 2, size: 2 }",
                "no field \"size\"",
            ),
            (
                "{ register: \"0x02\", bytes: 2, value: 1 }",
                "no field \"value\"",
            ),
            ("\"0x02\"", "a mapping"),
        ] {
            refused(ConfigFormat::Yaml, &one(entry), &[words]);
        }
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"i2c\"><manufacturer name=\"ti\">\
                 <part name=\"ina226\"><device name=\"a\">\
                 <reads>0x02</reads></device></part></manufacturer></type>"),
            &["holds its fields as elements"],
        );
    }

    /// A hardware node is written under its maker and part, in either
    /// language, and everything the layers may get wrong is refused, saying
    /// what to write.
    #[test]
    fn a_device_is_written_under_its_maker_and_part() {
        let yaml = |layers: &str| format!("devices:\n  - type i2c:\n{layers}");
        let node = "              - device: a\n";
        for (layers, words) in [
            // Straight under its type.
            ("      - device: a\n".to_string(), "under its maker and part"),
            // A maker that is not a maker's key.
            ("      - maker ti:\n".to_string(), "is not a maker"),
            // A maker written twice, and one with nothing in it.
            (
                format!(
                    "      - manufacturer ti:\n          - part unk-1:\n{node}\
                     \x20     - manufacturer ti:\n          - part unk-2:\n{node}"
                ),
                "manufacturer ti is written twice",
            ),
            ("      - manufacturer ti:\n".to_string(), "has no parts"),
            // In capitals.
            (
                format!("      - manufacturer TI:\n          - part unk-1:\n{node}"),
                "write it in lower case",
            ),
            // A part written twice, and one with no nodes.
            (
                format!(
                    "      - manufacturer ti:\n          - part unk-1:\n{node}\
                     \x20         - part unk-1:\n{node}"
                ),
                "part unk-1 is written twice",
            ),
            (
                "      - manufacturer ti:\n          - part unk-1:\n".to_string(),
                "has no nodes",
            ),
            // A part TCS knows under another maker, or of a kind it is not.
            (
                format!("      - manufacturer te:\n          - part tmp101:\n{node}"),
                "written under manufacturer ti,",
            ),
            (
                format!("      - manufacturer ti:\n          - part lm71:\n{node}"),
                "cannot be an i2c node",
            ),
            // An unknown part's number badly written.
            (
                format!("      - manufacturer unknown:\n          - part unk-01:\n{node}"),
                "no leading zeros",
            ),
        ] {
            refused(ConfigFormat::Yaml, &yaml(&layers), &[words]);
        }
        // A maker on a node that is not hardware, or on a hardware node.
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type network:\n      - device: a\n        \
             manufacturer ti: x\n",
            &["only hardware has a maker"],
        );
        // A maker TCS does not know, and a part number it does not, are
        // read: they are not checked against anything.
        let file = read(
            ConfigFormat::Yaml,
            &yaml(&format!(
                "      - manufacturer keller:\n          - part 9ld:\n{node}"
            )),
        )
        .expect("a part TCS does not know");
        assert_eq!(
            file.devices[0].nodes[0].part.as_ref().map(|p| &p.part[..]),
            Some("9ld")
        );

        let xml_of =
            |inside: &str| xml(&format!("<type name=\"i2c\">{inside}</type>"));
        for (inside, words) in [
            ("<device name=\"a\"/>", "inside its maker and part"),
            ("<manufacturer name=\"ti\"/>", "has no parts"),
            (
                "<manufacturer name=\"ti\"><part name=\"unk-1\"/></manufacturer>",
                "has no nodes",
            ),
            (
                "<manufacturer name=\"ti\"><device name=\"a\"/></manufacturer>",
                "holds <part",
            ),
            (
                "<manufacturer name=\"ti\"><part name=\"lm71\">\
                 <device name=\"a\"/></part></manufacturer>",
                "cannot be an i2c node",
            ),
            (
                "<manufacturer><part name=\"unk-1\"><device name=\"a\"/>\
                 </part></manufacturer>",
                "has no name",
            ),
        ] {
            refused(ConfigFormat::Xml, &xml_of(inside), &[words]);
        }
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"network\"><device name=\"a\">\
                  <manufacturer>ti</manufacturer></device></type>"),
            &["only hardware has a maker"],
        );
    }

    /// A type that is not one of its section's is refused, told where it
    /// belongs, in either language.
    #[test]
    fn a_type_of_another_section_is_refused() {
        refused(
            ConfigFormat::Yaml,
            "vehicle:\n  - type i2c:\n      - compute: a\n",
            &["i2c is a type of the devices section"],
        );
        refused(
            ConfigFormat::Xml,
            "<configuration><vehicle><type name=\"i2c\">\
             <compute name=\"a\"/></type></vehicle></configuration>",
            &["i2c is a type of the devices section"],
        );
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type bogus:\n      - device: a\n",
            &["bogus is not a type of node the devices section holds"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"bogus\"><device name=\"a\"/></type>"),
            &["bogus is not a type of node the devices section holds"],
        );
    }

    /// The key that names a type is the word, one space, and the type.
    #[test]
    fn a_type_key_is_type_one_space_and_a_name() {
        for key in ["type  i2c", "typei2c", "Type i2c", "type i2c x", "kind"] {
            refused(
                ConfigFormat::Yaml,
                &format!("devices:\n  - \"{key}\":\n      - device: a\n"),
                &[],
            );
        }
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - \"type \":\n      - device: a\n",
            &["names no type"],
        );
    }

    /// A node says no type of its own, in either language.
    #[test]
    fn a_node_with_a_type_of_its_own_is_refused() {
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - device: a\n        type: device-file\n",
            &["says a type of its own"],
        );
        refused(
            ConfigFormat::Xml,
            &xml(
                "<type name=\"device-file\"><device name=\"a\" type=\"i2c\"/></type>",
            ),
            &["says a type of its own"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><device name=\"a\"><type>device-file</type>\
                 </device></type>"),
            &["says a type of its own"],
        );
    }

    /// Every node is named, and not with an empty name.
    #[test]
    fn a_node_without_a_name_is_refused() {
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - address: \"0x48\"\n",
            &["has no name", "- device: <name>"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><device><address>1</address></device>\
                  </type>"),
            &["has no name"],
        );
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - device: \"\"\n",
            &["empty name"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><device name=\"\"/></type>"),
            &["empty name"],
        );
        // A name of nothing but space is not read as an empty one: it is
        // refused as a value with space in it.
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><device name=\" \"/></type>"),
            &["<device name=...>", "nothing in it but space"],
        );
        // And named by the word for its section and nothing else.
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - name: a\n",
            &["not by `name:`"],
        );
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - compute: a\n",
            &["written `- device: <name>`"],
        );
        refused(
            ConfigFormat::Xml,
            &xml(
                "<type name=\"device-file\"><device name=\"a\"><name>a</name>\
                  </device></type>",
            ),
            &["not by <name>"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><compute name=\"a\"/></type>"),
            &["<compute>"],
        );
    }

    /// A word a node says twice is refused, in either language; a link and
    /// a listed attribute repeat in XML, which is how XML writes a list.
    #[test]
    fn a_word_said_twice_is_refused() {
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - device: a\n        \
             address: \"1\"\n        address: \"2\"\n",
            &["address"],
        );
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - device: a\n        \
             device: b\n",
            &["device"],
        );
        refused(
            ConfigFormat::Xml,
            &xml(
                "<type name=\"device-file\"><device name=\"a\"><address>1</address>\
                  <address>2</address></device></type>",
            ),
            &["states <address> twice"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><device name=\"a\"><group>g</group>\
                  <group>h</group></device></type>"),
            &["states <group> twice"],
        );
        let file = read(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><device name=\"a\">\
                 <world-out>b.a</world-out>\
                 <world-out>c.a</world-out>\
                 </device></type>"),
        )
        .expect("a link to two places");
        assert_eq!(file.devices[0].nodes[0].world_out, ["b.a", "c.a"]);
    }

    /// A type grouped twice in one section is refused: its nodes go under
    /// one.
    #[test]
    fn a_type_grouped_twice_is_refused() {
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n      - device: a\n  \
             - type device-file:\n      - device: b\n",
            &["type device-file is written twice in devices"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"><device name=\"a\"/></type>\
                  <type name=\"device-file\"><device name=\"b\"/></type>"),
            &["type device-file is written twice in devices"],
        );
        // And a type with nothing in it says nothing.
        refused(
            ConfigFormat::Yaml,
            "devices:\n  - type device-file:\n",
            &["has no nodes"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\"/>"),
            &["has no nodes"],
        );
    }

    /// An attribute an XML node element does not have is refused.
    #[test]
    fn an_xml_node_has_a_name_attribute_and_no_other() {
        refused(
            ConfigFormat::Xml,
            &xml(
                "<type name=\"device-file\"><device name=\"a\" address=\"1\"/>\
                  </type>",
            ),
            &["the attribute address"],
        );
        refused(
            ConfigFormat::Xml,
            &xml("<type name=\"device-file\" x=\"1\"><device name=\"a\"/></type>"),
            &["the attribute x"],
        );
    }

    /// The editor's entries name their nodes as the sections do.
    #[test]
    fn a_position_names_its_node() {
        refused(
            ConfigFormat::Yaml,
            "tcs-cfge:\n  nodes:\n    - { x: 1, y: 2 }\n",
            &["names no node"],
        );
        refused(
            ConfigFormat::Yaml,
            "tcs-cfge:\n  nodes:\n    - { node: a, x: 1 }\n",
            &["says no y"],
        );
        refused(
            ConfigFormat::Yaml,
            "tcs-cfge:\n  nodes:\n    - { node: a, x: 1, y: up }\n",
            &["not a whole number"],
        );
        refused(
            ConfigFormat::Yaml,
            "tcs-cfge:\n  nodes:\n    - { node: a, x: 1, y: 2 }\n    \
             - { node: a, x: 3, y: 4 }\n",
            &["twice"],
        );
        refused(
            ConfigFormat::Xml,
            "<configuration><tcs-cfge><nodes><node x=\"1\" y=\"2\"/></nodes>\
             </tcs-cfge></configuration>",
            &["names no node"],
        );
    }

    /// Every file of `tests/refused` is refused. The Python reader is held
    /// to the same files by `python/tests/test_configuration.py`, so the
    /// two refuse the same things.
    #[test]
    fn every_file_the_two_readers_refuse_is_refused() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/refused");
        let mut files: Vec<std::path::PathBuf> = tcsos::fs::read_dir(&dir)
            .expect("tests/refused")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        files.sort();
        assert!(files.len() > 20, "{files:?}");
        for file in files {
            let why = Graph::load(&file)
                .map(|_| ())
                .expect_err(&format!("{} is read", file.display()));
            assert!(
                why.to_string().contains("line"),
                "{}: {why}",
                file.display()
            );
        }
    }

    /// An `unk-` part number names one part across the whole configuration,
    /// its included files with it, so one under two makers is a problem;
    /// and a device at an address its part cannot answer at is one too.
    #[test]
    fn a_part_is_held_to_what_the_configuration_says_of_it() {
        use crate::graph::check::Problem;
        let dir = tempfile::tempdir().expect("a directory");
        let top = dir.path().join("top.ytcs");
        tcsos::fs::write(
            &top,
            "include:\n  - subdiagram: other\n    path: other\n\
             devices:\n  - type i2c:\n      - manufacturer ti:\n          \
             - part unk-3:\n              - device: a\n          \
             - part ina226:\n              - device: monitor\n                \
             address: \"0x50\"\n",
        )
        .expect("written");
        tcsos::fs::write(
            dir.path().join("other.ytcs"),
            "devices:\n  - type spi:\n      - manufacturer unknown:\n          \
             - part unk-3:\n              - device: b\n",
        )
        .expect("written");
        let graph = Graph::load(&top).expect("it reads");
        assert_eq!(
            graph.parts["a"],
            crate::graph::PartOf {
                manufacturer: "ti".to_string(),
                part: "unk-3".to_string(),
            }
        );
        let problems = graph.check();
        let twice = problems
            .iter()
            .find(|p| matches!(p, Problem::UnknownPartTwice { .. }))
            .expect("unk-3 under two makers");
        assert!(twice.describe().contains("manufacturer ti"), "{problems:?}");
        assert!(
            twice.describe().contains("manufacturer unknown"),
            "{problems:?}"
        );
        let address = problems
            .iter()
            .find(|p| matches!(p, Problem::NotAtPartAddress { .. }))
            .expect("an INA226 at 0x50");
        assert!(
            address.describe().contains("0x40 to 0x4f"),
            "{}",
            address.describe()
        );
    }

    /// A part's datasheet, given at its layer in either spelling, reaches
    /// every node of the part; and each way one can be wrong is refused,
    /// as it is read or, for two entries that disagree, by the checks.
    #[test]
    fn a_part_may_be_given_its_datasheet() {
        use crate::graph::check::Problem;
        let sheet = "https://example.com/unk-3.pdf";
        let dir = tempfile::tempdir().expect("a directory");
        let read = |name: &str, text: &str| {
            let path = dir.path().join(name);
            tcsos::fs::write(&path, text).expect("written");
            Graph::load(&path).map_err(|why| why.to_string())
        };
        let yaml = |under: &str, part: &str| {
            format!(
                "devices:\n  - type i2c:\n      - manufacturer {under}:\n          \
                 - part {part}:\n"
            )
        };
        let node = |name: &str| format!("              - device: {name}\n");
        let given = |address: &str| {
            format!("              - datasheet: \"{address}\"\n")
        };

        // First in the part's list, in YAML; on the part, in XML.
        let graph = read(
            "a.ytcs",
            &(yaml("unknown", "unk-3")
                + &given(sheet)
                + &node("a")
                + &node("b")),
        )
        .expect("a datasheet first is read");
        assert_eq!(graph.datasheets["a"], sheet);
        assert_eq!(graph.datasheets["b"], sheet);
        let graph = read(
            "a.xtcs",
            &format!(
                "<configuration><devices><type name=\"i2c\">\
                 <manufacturer name=\"unknown\"><part name=\"unk-3\" \
                 datasheet=\"{sheet}\"><device name=\"a\"/></part>\
                 </manufacturer></type></devices></configuration>"
            ),
        )
        .expect("a datasheet on the part is read");
        assert_eq!(graph.datasheets["a"], sheet);

        // After a node, twice, with another key, not an address, and for a
        // part whose datasheet is known already.
        for (text, says) in [
            (
                yaml("unknown", "unk-3") + &node("a") + &given(sheet),
                "after its nodes",
            ),
            (
                yaml("unknown", "unk-3")
                    + &given(sheet)
                    + &given(sheet)
                    + &node("a"),
                "twice",
            ),
            (
                yaml("unknown", "unk-3")
                    + &given(sheet)
                    + "                address: \"0x48\"\n"
                    + &node("a"),
                "an entry of its own",
            ),
            (
                yaml("unknown", "unk-3") + &given("example.com") + &node("a"),
                "not a web address",
            ),
            (
                yaml("ti", "ina226") + &given(sheet) + &node("a"),
                "known already",
            ),
        ] {
            let why = read("bad.ytcs", &text).expect_err(&text);
            assert!(why.contains(says), "{why}");
        }
        let why = read(
            "bad.xtcs",
            "<configuration><devices><type name=\"i2c\">\
             <manufacturer name=\"ti\"><part name=\"ina226\" \
             datasheet=\"https://example.com/x.pdf\"><device name=\"a\"/>\
             </part></manufacturer></type></devices></configuration>",
        )
        .expect_err("a known part's datasheet in XML");
        assert!(why.contains("known already"), "{why}");

        // Two entries of one part, disagreeing.
        let graph = read(
            "two.ytcs",
            &(yaml("unknown", "unk-3")
                + &given(sheet)
                + &node("a")
                + "  - type spi:\n      - manufacturer unknown:\n          \
                   - part unk-3:\n"
                + &given("https://example.com/other.pdf")
                + &node("b")),
        )
        .expect("it reads");
        assert!(graph
            .check()
            .iter()
            .any(|p| matches!(p, Problem::DatasheetTwice { .. })));
    }

    /// A register-mapped device under a part TCS knows the registers of is
    /// held to them: a register the part has not, a size not its own, a
    /// write to one it does not let be written; one that is right is not.
    #[test]
    fn a_register_list_is_held_to_its_parts_registers() {
        use crate::graph::check::Problem;
        let dir = tempfile::tempdir().expect("a directory");
        let top = dir.path().join("top.ytcs");
        let monitor = |name: &str, setup: &str, reads: &str| {
            format!(
                "              - device: {name}\n\
                 \x20               address: \"0x40\"\n\
                 \x20               setup:\n{setup}\
                 \x20               reads:\n{reads}"
            )
        };
        let entry = |text: &str| format!("                  - {text}\n");
        tcsos::fs::write(
            &top,
            format!(
                "devices:\n  - type i2c:\n      - manufacturer ti:\n\
                 \x20         - part ina226:\n{}{}",
                monitor(
                    "right",
                    &entry("{ register: \"0x05\", bytes: 2, value: 2560 }"),
                    &(entry("{ register: \"0x02\", bytes: 2 }")
                        + &entry("{ register: \"0xFE\", bytes: 2 }")),
                ),
                monitor(
                    "wrong",
                    &entry("{ register: \"0x02\", bytes: 2, value: 1 }"),
                    &(entry("{ register: \"0x09\", bytes: 2 }")
                        + &entry("{ register: \"0x04\", bytes: 1 }")),
                ),
            ),
        )
        .expect("written");
        let graph = Graph::load(&top).expect("it reads");
        let said: Vec<(String, String)> = graph
            .check()
            .iter()
            .filter_map(|p| match p {
                Problem::NotPartRegister { node, .. } => {
                    Some((node.clone(), p.describe()))
                }
                _ => None,
            })
            .collect();
        assert!(said.iter().all(|(node, _)| node == "wrong"), "{said:?}");
        for words in [
            "setup is wrong: the ina226's register 0x02, bus voltage, cannot \
             be written: only 0x00, 0x05, 0x06, 0x07 can",
            "reads is wrong: the ina226 has no register 0x09",
            "register 0x04, current, is 2 bytes, not 1",
        ] {
            assert!(
                said.iter().any(|(_, why)| why.contains(words)),
                "{words:?} not in {said:?}"
            );
        }
    }

    /// A node's name is one across the whole configuration: two nodes of
    /// one name are refused, in one file or across an include.
    #[test]
    fn a_name_is_one_across_the_configuration() {
        let dir = tempfile::tempdir().expect("a directory");
        let top = dir.path().join("top.ytcs");
        tcsos::fs::write(
            &top,
            "devices:\n  - type device-file:\n      - device: a\n  \
             - type network:\n      - device: a\n",
        )
        .expect("written");
        let why = Graph::load(&top).expect_err("twice").to_string();
        assert!(why.contains("\"a\" twice in this file"), "{why}");

        tcsos::fs::write(
            &top,
            "include:\n  - subdiagram: other\n    path: other\ndevices:\n  - type device-file:\n      \
             - device: a\n",
        )
        .expect("written");
        tcsos::fs::write(
            dir.path().join("other.ytcs"),
            "vehicle:\n  - type ping:\n      - compute: a\n",
        )
        .expect("written");
        let why = Graph::load(&top).expect_err("across").to_string();
        assert!(why.contains("other.ytcs"), "{why}");
        assert!(why.contains("\"a\" here and in"), "{why}");
    }
}
