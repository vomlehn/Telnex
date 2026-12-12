//! Reading a configuration into a tree: the header's `tcs_config_parse` and
//! `tcs_config_free`.
//!
//! The tree is what the file says, the same from either language: each
//! section, and in it each thing as it is written, a node's lists apart from
//! its attributes and its attributes in the order written. It is the C
//! spelling of Python's `tcsprotocol.handler.tree`, made the same way: by a
//! handler for each language, which the one reader every program reads with
//! calls for each part, inner parts first.
//!
//! Everything the tree points to is held by the allocation it is the start
//! of, in a [`Said`] and in arrays of its own structures, whose buffers stay
//! where they are; `tcs_config_free` lets all of it go at once. Nothing in
//! the tree is changed once it is made, so it may be read from several
//! threads at once, and is freed once, from any thread, when none still
//! reads it.

use std::any::Any;
use std::ffi::{c_char, c_int};
use std::ptr;

use tcsprotocol::format::ConfigFormat;
use tcsprotocol::graph::handler::{xml, yaml};
use tcsprotocol::graph::superseded;
use tcsprotocol::{Scalar, TcsError};

use super::reading::{section_number, tcs_listeds, tcs_pairs, tcs_texts, Said};
use super::{fail, guard, out_of, text_of};

/// The language of a configuration's text, as `tcs_config_parse` is given
/// it: `TCS_CONFIG_YAML`.
pub const TCS_CONFIG_YAML: c_int = 0;

/// `TCS_CONFIG_XML`.
pub const TCS_CONFIG_XML: c_int = 1;

/// What an entry of `tcspecial` holds: a value, `TCS_CONFIG_VALUE`.
pub const TCS_CONFIG_VALUE: c_int = 0;

/// Values under names, `TCS_CONFIG_MAPPING`.
pub const TCS_CONFIG_MAPPING: c_int = 1;

/// An include, as the header's `tcs_config_include`.
#[repr(C)]
pub struct tcs_config_include {
    /// The subdiagram's name.
    subdiagram: *const c_char,
    /// The file, from the including file's directory, without its
    /// extension.
    path: *const c_char,
}

/// The exports, as the header's `tcs_config_exports`.
#[repr(C)]
pub struct tcs_config_exports {
    /// The names under world-in.
    world_in: tcs_texts,
    /// Under world-out.
    world_out: tcs_texts,
    /// Under moc-in.
    moc_in: tcs_texts,
    /// Under moc-out.
    moc_out: tcs_texts,
}

/// An entry of `tcspecial`, as the header's `tcs_config_setting`.
#[repr(C)]
pub struct tcs_config_setting {
    /// Its name.
    key: *const c_char,
    /// `TCS_CONFIG_VALUE` or `TCS_CONFIG_MAPPING`.
    kind: c_int,
    /// The value, for a value; else NULL.
    value: *const c_char,
    /// The names and values, for a mapping; else none.
    mapping: tcs_pairs,
}

/// A device group, as the header's `tcs_config_group`.
#[repr(C)]
pub struct tcs_config_group {
    /// Its name.
    name: *const c_char,
    /// Its interval, as written.
    polling_interval: *const c_char,
}

/// A node, as the header's `tcs_config_node`.
#[repr(C)]
pub struct tcs_config_node {
    /// Its section: a `TCS_SECTION_` number.
    section: c_int,
    /// Its type.
    node_type: *const c_char,
    /// The maker it is written under, or NULL for a type not hardware.
    manufacturer: *const c_char,
    /// The part number it is written under, or NULL.
    part: *const c_char,
    /// The datasheet its part gives, or NULL.
    datasheet: *const c_char,
    /// Its name.
    name: *const c_char,
    /// Its group, or NULL.
    group: *const c_char,
    /// Its attributes, in the order written.
    attributes: tcs_pairs,
    /// Each attribute written as a list.
    listed: tcs_listeds,
    /// Its world-out links.
    world_out: tcs_texts,
    /// Its moc-out links.
    moc_out: tcs_texts,
    /// Its world-in names.
    world_in: tcs_texts,
    /// Its moc-in names.
    moc_in: tcs_texts,
}

/// A type of a node section and its nodes, as the header's
/// `tcs_config_typed`.
#[repr(C)]
pub struct tcs_config_typed {
    /// Its section: a `TCS_SECTION_` number.
    section: c_int,
    /// The type.
    node_type: *const c_char,
    /// Its nodes, in the order written.
    nodes: *const tcs_config_node,
    /// How many.
    node_count: usize,
}

/// A command binding, as the header's `tcs_config_command`.
#[repr(C)]
pub struct tcs_config_command {
    /// The gateway node the command arrives on.
    from: *const c_char,
    /// What it sets: `node.attribute`.
    sets: *const c_char,
}

/// Where the editor drew a node, as the header's `tcs_config_placed`.
#[repr(C)]
pub struct tcs_config_placed {
    /// The node.
    node: *const c_char,
    /// Across.
    x: i32,
    /// Down.
    y: i32,
}

/// A concern set aside, as the header's `tcs_config_aside`.
#[repr(C)]
pub struct tcs_config_aside {
    /// The node.
    node: *const c_char,
    /// The concern.
    concern: *const c_char,
}

/// The editor's section, as the header's `tcs_config_editor`.
#[repr(C)]
pub struct tcs_config_editor {
    /// Where each node was drawn.
    nodes: *const tcs_config_placed,
    /// How many.
    node_count: usize,
    /// The concerns set aside.
    set_aside: *const tcs_config_aside,
    /// How many.
    set_aside_count: usize,
}

/// A whole file, as the header's `tcs_config`.
#[repr(C)]
pub struct tcs_config {
    /// XML's `xmlns:xsi`, or NULL.
    xml_schema_namespace: *const c_char,
    /// XML's schema, or NULL.
    xml_schema_location: *const c_char,
    /// The description, or NULL.
    description: *const c_char,
    /// The includes.
    include: *const tcs_config_include,
    /// How many.
    include_count: usize,
    /// The exports, or NULL.
    exports: *const tcs_config_exports,
    /// Whether the file has a `tcspecial` section.
    has_tcspecial: c_int,
    /// Its entries, in the order written.
    tcspecial: *const tcs_config_setting,
    /// How many.
    tcspecial_count: usize,
    /// The device groups.
    device_groups: *const tcs_config_group,
    /// How many.
    device_group_count: usize,
    /// The types of `gateways`.
    gateways: *const tcs_config_typed,
    /// How many.
    gateway_count: usize,
    /// The types of `vehicle`.
    vehicle: *const tcs_config_typed,
    /// How many.
    vehicle_count: usize,
    /// The types of `devices`.
    devices: *const tcs_config_typed,
    /// How many.
    device_count: usize,
    /// The command bindings.
    commands: *const tcs_config_command,
    /// How many.
    command_count: usize,
    /// The editor's section, or NULL.
    editor: *const tcs_config_editor,
}

/// A tree and everything it points to, in one allocation: the pointer C is
/// given is to `file`, its first member, and so to the whole.
#[repr(C)]
struct Owned {
    /// The tree.
    file: tcs_config,
    /// What its pointers point to.
    held: Building,
}

/// The handler that makes the tree, and holds what it points to.
#[derive(Default)]
struct Building {
    /// The strings, and the arrays of strings, pairs and lists.
    said: Said,
    /// Each array of the tree's own structures, a `Vec` boxed, whose
    /// buffer stays where it is.
    arrays: Vec<Box<dyn Any>>,
    /// Each structure the tree points to one of, boxed.
    ones: Vec<Box<dyn Any>>,
}

impl Building {
    /// Holds an array of structures for C.
    ///
    /// # Arguments
    ///
    /// * `items` - The structures.
    ///
    /// # Returns
    ///
    /// Where they are, and how many.
    fn array<T: 'static>(&mut self, items: Vec<T>) -> (*const T, usize) {
        let shown = (items.as_ptr(), items.len());
        self.arrays.push(Box::new(items));
        shown
    }

    /// Holds one structure for C.
    ///
    /// # Arguments
    ///
    /// * `item` - The structure, or `None`.
    ///
    /// # Returns
    ///
    /// Where it is, or NULL.
    fn one<T: 'static>(&mut self, item: Option<T>) -> *const T {
        item.map_or(ptr::null(), |item| {
            let held = Box::new(item);
            let at: *const T = &*held;
            self.ones.push(held);
            at
        })
    }

    /// Makes an entry of `tcspecial`.
    ///
    /// # Arguments
    ///
    /// * `key`     - Its name.
    /// * `value`   - Its value, for a value.
    /// * `mapping` - Its names and values, for a mapping.
    ///
    /// # Returns
    ///
    /// The entry.
    ///
    /// # Errors
    ///
    /// Where a string holds a NUL.
    fn setting(
        &mut self,
        key: &str,
        value: Option<&Scalar>,
        mapping: &[(String, Scalar)],
    ) -> yaml::Made<tcs_config_setting> {
        Ok(tcs_config_setting {
            key: self.said.text(key)?,
            kind: if value.is_some() {
                TCS_CONFIG_VALUE
            } else {
                TCS_CONFIG_MAPPING
            },
            value: self.said.maybe(value.map(Scalar::as_str))?,
            mapping: self.said.pairs(mapping)?,
        })
    }

    /// Makes the editor's section.
    ///
    /// # Arguments
    ///
    /// * `nodes`     - Where each node was drawn.
    /// * `set_aside` - The concerns set aside.
    ///
    /// # Returns
    ///
    /// The section.
    fn editor(
        &mut self,
        nodes: Vec<tcs_config_placed>,
        set_aside: Vec<tcs_config_aside>,
    ) -> tcs_config_editor {
        let (nodes, node_count) = self.array(nodes);
        let (set_aside, set_aside_count) = self.array(set_aside);
        tcs_config_editor {
            nodes,
            node_count,
            set_aside,
            set_aside_count,
        }
    }

    /// Makes a whole file of its parts.
    ///
    /// # Arguments
    ///
    /// * `schema` - XML's `xmlns:xsi` and schema, each or `None`.
    /// * `parts`  - The file's sections.
    ///
    /// # Returns
    ///
    /// The file.
    ///
    /// # Errors
    ///
    /// Where a string holds a NUL.
    fn file(
        &mut self,
        schema: (Option<&str>, Option<&str>),
        parts: FileOf,
    ) -> yaml::Made<tcs_config> {
        let (include, include_count) = self.array(parts.include);
        let has_tcspecial = c_int::from(parts.tcspecial.is_some());
        let (tcspecial, tcspecial_count) =
            self.array(parts.tcspecial.unwrap_or_default());
        let (device_groups, device_group_count) =
            self.array(parts.device_groups);
        let (gateways, gateway_count) = self.array(parts.gateways);
        let (vehicle, vehicle_count) = self.array(parts.vehicle);
        let (devices, device_count) = self.array(parts.devices);
        let (commands, command_count) = self.array(parts.commands);
        Ok(tcs_config {
            xml_schema_namespace: self.said.maybe(schema.0)?,
            xml_schema_location: self.said.maybe(schema.1)?,
            description: self.said.maybe(parts.description.as_deref())?,
            include,
            include_count,
            exports: self.one(parts.exports),
            has_tcspecial,
            tcspecial,
            tcspecial_count,
            device_groups,
            device_group_count,
            gateways,
            gateway_count,
            vehicle,
            vehicle_count,
            devices,
            device_count,
            commands,
            command_count,
            editor: self.one(parts.editor),
        })
    }

    /// Makes a type and its nodes.
    ///
    /// # Arguments
    ///
    /// * `section`   - Its section.
    /// * `node_type` - The type.
    /// * `nodes`     - Its nodes.
    ///
    /// # Returns
    ///
    /// The type.
    ///
    /// # Errors
    ///
    /// Where a string holds a NUL.
    fn typed(
        &mut self,
        section: tcsprotocol::graph::Section,
        node_type: &str,
        nodes: Vec<tcs_config_node>,
    ) -> yaml::Made<tcs_config_typed> {
        let (nodes, node_count) = self.array(nodes);
        Ok(tcs_config_typed {
            section: section_number(section),
            node_type: self.said.text(node_type)?,
            nodes,
            node_count,
        })
    }
}

/// A file's sections, as either language's parts give them.
struct FileOf {
    /// The description.
    description: Option<String>,
    /// The includes.
    include: Vec<tcs_config_include>,
    /// The exports.
    exports: Option<tcs_config_exports>,
    /// The entries of `tcspecial`, where the file has the section.
    tcspecial: Option<Vec<tcs_config_setting>>,
    /// The device groups.
    device_groups: Vec<tcs_config_group>,
    /// The types of `gateways`.
    gateways: Vec<tcs_config_typed>,
    /// The types of `vehicle`.
    vehicle: Vec<tcs_config_typed>,
    /// The types of `devices`.
    devices: Vec<tcs_config_typed>,
    /// The command bindings.
    commands: Vec<tcs_config_command>,
    /// The editor's section.
    editor: Option<tcs_config_editor>,
}

/// Makes a node of its parts, which the two languages' readers give with
/// the same names.
macro_rules! node_of {
    ($held:expr, $parts:expr) => {{
        let said = &mut $held.said;
        let parts = $parts;
        Ok(tcs_config_node {
            section: section_number(parts.section),
            node_type: said.text(&parts.node_type)?,
            manufacturer: said.maker(parts.part.as_ref())?,
            part: said.part(parts.part.as_ref())?,
            datasheet: said.maybe(parts.datasheet.as_deref())?,
            name: said.text(&parts.name)?,
            group: said.maybe(parts.group.as_deref())?,
            attributes: said.pairs(&parts.attributes)?,
            listed: said.listeds(&parts.listed)?,
            world_out: said.texts(&parts.world_out)?,
            moc_out: said.texts(&parts.moc_out)?,
            world_in: said.texts(&parts.world_in)?,
            moc_in: said.texts(&parts.moc_in)?,
        })
    }};
}

/// Makes the exports of their parts, which the two languages' readers
/// give with the same names.
macro_rules! exports_of {
    ($held:expr, $parts:expr) => {{
        let said = &mut $held.said;
        let parts = $parts;
        Ok(tcs_config_exports {
            world_in: said.texts(&parts.world_in)?,
            world_out: said.texts(&parts.world_out)?,
            moc_in: said.texts(&parts.moc_in)?,
            moc_out: said.texts(&parts.moc_out)?,
        })
    }};
}

impl yaml::Handler for Building {
    type Include = tcs_config_include;
    type Exports = tcs_config_exports;
    type Setting = tcs_config_setting;
    type Group = tcs_config_group;
    type Node = tcs_config_node;
    type Typed = tcs_config_typed;
    type Command = tcs_config_command;
    type Placed = tcs_config_placed;
    type Aside = tcs_config_aside;
    type Editor = tcs_config_editor;
    type File = tcs_config;

    /// Makes an include.
    fn include(
        &mut self,
        parts: yaml::IncludeParts,
    ) -> yaml::Made<tcs_config_include> {
        Ok(tcs_config_include {
            subdiagram: self.said.text(&parts.subdiagram)?,
            path: self.said.text(&parts.path)?,
        })
    }

    /// Makes the exports.
    fn exports(
        &mut self,
        parts: yaml::ExportsParts,
    ) -> yaml::Made<tcs_config_exports> {
        exports_of!(self, &parts)
    }

    /// Makes an entry of `tcspecial`.
    fn setting(
        &mut self,
        parts: yaml::SettingParts,
    ) -> yaml::Made<tcs_config_setting> {
        match &parts.value {
            yaml::Setting::Scalar(value) => {
                self.setting(&parts.key, Some(value), &[])
            }
            yaml::Setting::Mapping(values) => {
                self.setting(&parts.key, None, values)
            }
        }
    }

    /// Makes a device group.
    fn group(
        &mut self,
        parts: yaml::GroupParts,
    ) -> yaml::Made<tcs_config_group> {
        Ok(tcs_config_group {
            name: self.said.text(&parts.name)?,
            polling_interval: self.said.text(&parts.polling_interval)?,
        })
    }

    /// Makes a node.
    fn node(&mut self, parts: yaml::NodeParts) -> yaml::Made<tcs_config_node> {
        node_of!(self, &parts)
    }

    /// Makes a type and its nodes.
    fn typed(
        &mut self,
        parts: yaml::TypedParts<Self>,
    ) -> yaml::Made<tcs_config_typed> {
        self.typed(parts.section, &parts.node_type, parts.nodes)
    }

    /// Makes a command binding.
    fn command(
        &mut self,
        parts: yaml::CommandParts,
    ) -> yaml::Made<tcs_config_command> {
        Ok(tcs_config_command {
            from: self.said.text(&parts.from)?,
            sets: self.said.text(&parts.sets)?,
        })
    }

    /// Makes an entry of the editor's `nodes`.
    fn placed(
        &mut self,
        parts: yaml::PlacedParts,
    ) -> yaml::Made<tcs_config_placed> {
        Ok(tcs_config_placed {
            node: self.said.text(&parts.node)?,
            x: parts.x,
            y: parts.y,
        })
    }

    /// Makes an entry of the editor's `set-aside`.
    fn aside(
        &mut self,
        parts: yaml::AsideParts,
    ) -> yaml::Made<tcs_config_aside> {
        Ok(tcs_config_aside {
            node: self.said.text(&parts.node)?,
            concern: self.said.text(&parts.concern)?,
        })
    }

    /// Makes the editor's section.
    fn editor(
        &mut self,
        parts: yaml::EditorParts<Self>,
    ) -> yaml::Made<tcs_config_editor> {
        Ok(Building::editor(self, parts.nodes, parts.set_aside))
    }

    /// Makes the file.
    fn file(&mut self, parts: yaml::FileParts<Self>) -> yaml::Made<tcs_config> {
        Building::file(
            self,
            (None, None),
            FileOf {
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
        )
    }
}

impl xml::Handler for Building {
    type Include = tcs_config_include;
    type Exports = tcs_config_exports;
    type Setting = tcs_config_setting;
    type Group = tcs_config_group;
    type Node = tcs_config_node;
    type Typed = tcs_config_typed;
    type Command = tcs_config_command;
    type Placed = tcs_config_placed;
    type Aside = tcs_config_aside;
    type Editor = tcs_config_editor;
    type File = tcs_config;

    /// Makes an include.
    fn include(
        &mut self,
        parts: xml::IncludeParts,
    ) -> xml::Made<tcs_config_include> {
        Ok(tcs_config_include {
            subdiagram: self.said.text(&parts.name)?,
            path: self.said.text(&parts.path)?,
        })
    }

    /// Makes the exports.
    fn exports(
        &mut self,
        parts: xml::ExportsParts,
    ) -> xml::Made<tcs_config_exports> {
        exports_of!(self, &parts)
    }

    /// Makes an entry of `tcspecial`.
    fn setting(
        &mut self,
        parts: xml::SettingParts,
    ) -> xml::Made<tcs_config_setting> {
        match &parts.value {
            xml::Setting::Text(value) => {
                self.setting(&parts.element, Some(value), &[])
            }
            xml::Setting::Elements(values) => {
                self.setting(&parts.element, None, values)
            }
        }
    }

    /// Makes a device group.
    fn group(&mut self, parts: xml::GroupParts) -> xml::Made<tcs_config_group> {
        Ok(tcs_config_group {
            name: self.said.text(&parts.name)?,
            polling_interval: self.said.text(&parts.polling_interval)?,
        })
    }

    /// Makes a node.
    fn node(&mut self, parts: xml::NodeParts) -> xml::Made<tcs_config_node> {
        node_of!(self, &parts)
    }

    /// Makes a type and its nodes.
    fn typed(
        &mut self,
        parts: xml::TypedParts<Self>,
    ) -> xml::Made<tcs_config_typed> {
        self.typed(parts.section, &parts.name, parts.nodes)
    }

    /// Makes a command binding.
    fn command(
        &mut self,
        parts: xml::CommandParts,
    ) -> xml::Made<tcs_config_command> {
        Ok(tcs_config_command {
            from: self.said.text(&parts.from)?,
            sets: self.said.text(&parts.sets)?,
        })
    }

    /// Makes an entry of the editor's `<nodes>`.
    fn placed(
        &mut self,
        parts: xml::PlacedParts,
    ) -> xml::Made<tcs_config_placed> {
        Ok(tcs_config_placed {
            node: self.said.text(&parts.name)?,
            x: parts.x,
            y: parts.y,
        })
    }

    /// Makes an entry of the editor's `<set-aside>`.
    fn aside(&mut self, parts: xml::AsideParts) -> xml::Made<tcs_config_aside> {
        Ok(tcs_config_aside {
            node: self.said.text(&parts.name)?,
            concern: self.said.text(&parts.concern)?,
        })
    }

    /// Makes the editor's section.
    fn editor(
        &mut self,
        parts: xml::EditorParts<Self>,
    ) -> xml::Made<tcs_config_editor> {
        Ok(Building::editor(self, parts.nodes, parts.set_aside))
    }

    /// Makes the file.
    fn file(&mut self, parts: xml::FileParts<Self>) -> xml::Made<tcs_config> {
        Building::file(
            self,
            (
                parts.xml_schema_namespace.as_deref(),
                parts.xml_schema_location.as_deref(),
            ),
            FileOf {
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
        )
    }
}

/// Reads a configuration's text into a tree.
///
/// # Arguments
///
/// * `text`   - The file's text, NUL-terminated.
/// * `format` - `TCS_CONFIG_YAML` or `TCS_CONFIG_XML`.
/// * `file`   - Where the tree is written.
///
/// # Returns
///
/// 0, or -1 with the reason left for `tcs_last_error`.
///
/// # Safety
///
/// `text` NULL or a NUL-terminated string; `file` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_config_parse(
    text: *const c_char,
    format: c_int,
    file: *mut *const tcs_config,
) -> c_int {
    guard(-1, || {
        let text = text_of(text, "the text")?;
        let file = out_of(file, "where the tree goes")?;
        let format = match format {
            TCS_CONFIG_YAML => ConfigFormat::Yaml,
            TCS_CONFIG_XML => ConfigFormat::Xml,
            other => {
                return Err(fail(format_args!(
                    "{other} is not a language a configuration is written \
                     in: give TCS_CONFIG_YAML or TCS_CONFIG_XML"
                )))
            }
        };
        if let Some(why) = superseded(text, format) {
            return Err(fail(TcsError::Config(why)));
        }
        // Allocates: the reading of a file, for a station starting.
        let mut held = Building::default();
        let made = match format {
            ConfigFormat::Yaml => yaml::parse(text, &mut held),
            ConfigFormat::Xml => xml::parse(text, &mut held),
        }
        .map_err(fail)?;
        let owned = Box::new(Owned { file: made, held });
        *file = Box::into_raw(owned).cast_const().cast::<tcs_config>();
        Ok(0)
    })
}

/// Frees a tree `tcs_config_parse` made, and everything in it.
///
/// # Arguments
///
/// * `file` - The tree, or NULL.
///
/// # Safety
///
/// `file` NULL or a tree `tcs_config_parse` made and not yet freed, which
/// nothing reads any more.
#[no_mangle]
pub unsafe extern "C" fn tcs_config_free(file: *const tcs_config) {
    if !file.is_null() {
        // SAFETY: the tree is the first member of the Owned it was made
        // as, so the pointer is to that Owned, which is freed once.
        drop(Box::from_raw(file.cast_mut().cast::<Owned>()));
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{CStr, CString};

    use super::*;
    use crate::tcs_last_error;

    /// A string the tree holds, or "-" for NULL.
    ///
    /// # Arguments
    ///
    /// * `s` - The string, or NULL.
    ///
    /// # Returns
    ///
    /// It.
    fn text(s: *const c_char) -> String {
        if s.is_null() {
            return "-".into();
        }
        // SAFETY: the tree's strings are NUL-terminated and live as long
        // as it.
        unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
    }

    /// An array the tree holds, as a slice.
    ///
    /// # Arguments
    ///
    /// * `items` - Where it starts.
    /// * `count` - How many.
    ///
    /// # Returns
    ///
    /// It.
    fn slice<'a, T>(items: *const T, count: usize) -> &'a [T] {
        if count == 0 {
            return &[];
        }
        // SAFETY: the tree's arrays hold count items and live as long as
        // it.
        unsafe { std::slice::from_raw_parts(items, count) }
    }

    /// Strings the tree holds.
    ///
    /// # Arguments
    ///
    /// * `texts` - The strings.
    ///
    /// # Returns
    ///
    /// Them, joined by spaces.
    fn texts(texts: &tcs_texts) -> String {
        slice(texts.items, texts.count)
            .iter()
            .map(|s| text(*s))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Names and values the tree holds.
    ///
    /// # Arguments
    ///
    /// * `pairs` - The names and values.
    ///
    /// # Returns
    ///
    /// Them, as `name=value`, joined by spaces.
    fn pairs(pairs: &tcs_pairs) -> String {
        slice(pairs.items, pairs.count)
            .iter()
            .map(|p| format!("{}={}", text(p.key), text(p.value)))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// What a tree says, a line for each thing in it, in the order
    /// written; the XML schema left out, since only XML has one.
    ///
    /// # Arguments
    ///
    /// * `file` - The tree.
    ///
    /// # Returns
    ///
    /// The lines.
    fn said(file: &tcs_config) -> Vec<String> {
        let mut out = vec![format!("description {}", text(file.description))];
        for e in slice(file.include, file.include_count) {
            out.push(format!(
                "include {} {}",
                text(e.subdiagram),
                text(e.path)
            ));
        }
        // SAFETY: NULL or the tree's own exports.
        if let Some(e) = unsafe { file.exports.as_ref() } {
            out.push(format!(
                "exports [{}] [{}] [{}] [{}]",
                texts(&e.world_in),
                texts(&e.world_out),
                texts(&e.moc_in),
                texts(&e.moc_out)
            ));
        }
        out.push(format!("has tcspecial {}", file.has_tcspecial));
        for e in slice(file.tcspecial, file.tcspecial_count) {
            out.push(format!(
                "setting {} {} {} [{}]",
                text(e.key),
                e.kind,
                text(e.value),
                pairs(&e.mapping)
            ));
        }
        for g in slice(file.device_groups, file.device_group_count) {
            out.push(format!(
                "group {} {}",
                text(g.name),
                text(g.polling_interval)
            ));
        }
        for (typed, count) in [
            (file.gateways, file.gateway_count),
            (file.vehicle, file.vehicle_count),
            (file.devices, file.device_count),
        ] {
            for t in slice(typed, count) {
                out.push(format!("type {} {}", t.section, text(t.node_type)));
                for n in slice(t.nodes, t.node_count) {
                    let listed = slice(n.listed.items, n.listed.count)
                        .iter()
                        .map(|l| {
                            format!("{}=[{}]", text(l.key), texts(&l.values))
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    out.push(format!(
                        "node {} {} {} {} {} {} {} [{}] [{}] [{}] [{}] [{}] [{}]",
                        n.section,
                        text(n.node_type),
                        text(n.manufacturer),
                        text(n.part),
                        text(n.datasheet),
                        text(n.name),
                        text(n.group),
                        pairs(&n.attributes),
                        listed,
                        texts(&n.world_out),
                        texts(&n.moc_out),
                        texts(&n.world_in),
                        texts(&n.moc_in)
                    ));
                }
            }
        }
        for c in slice(file.commands, file.command_count) {
            out.push(format!("command {} {}", text(c.from), text(c.sets)));
        }
        // SAFETY: NULL or the tree's own editor's section.
        if let Some(e) = unsafe { file.editor.as_ref() } {
            for p in slice(e.nodes, e.node_count) {
                out.push(format!("placed {} {} {}", text(p.node), p.x, p.y));
            }
            for a in slice(e.set_aside, e.set_aside_count) {
                out.push(format!("aside {} {}", text(a.node), text(a.concern)));
            }
        }
        out
    }

    /// Reads a file into a tree.
    ///
    /// # Arguments
    ///
    /// * `text`   - The file's text.
    /// * `format` - Its language.
    ///
    /// # Returns
    ///
    /// The tree.
    ///
    /// # Errors
    ///
    /// Why the library refused the text, as it says it.
    fn parsed(text: &str, format: c_int) -> Result<*const tcs_config, String> {
        let text = CString::new(text).expect("no NUL");
        let mut file = ptr::null();
        // SAFETY: a NUL-terminated string, and somewhere to write.
        if unsafe { tcs_config_parse(text.as_ptr(), format, &mut file) } == 0 {
            Ok(file)
        } else {
            // SAFETY: this thread's error buffer, kept terminated.
            let why = unsafe { CStr::from_ptr(tcs_last_error()) };
            Err(why.to_string_lossy().into_owned())
        }
    }

    /// A sample of the echo examples.
    ///
    /// # Arguments
    ///
    /// * `extension` - `ytcs` or `xtcs`.
    ///
    /// # Returns
    ///
    /// Its text.
    fn sample(extension: &str) -> String {
        let path = format!(
            "{}/../examples/echo-common/samples/echo-sample.{extension}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).expect("the sample")
    }

    /// The two spellings of one configuration read into the same tree,
    /// but for XML's schema; and the tree keeps what the file says as it
    /// says it: a node's lists apart from its attributes, nothing added.
    #[test]
    fn both_spellings_read_into_the_same_tree() {
        let yaml = parsed(&sample("ytcs"), TCS_CONFIG_YAML).expect("read");
        let xml = parsed(&sample("xtcs"), TCS_CONFIG_XML).expect("read");
        // SAFETY: trees just made, freed below.
        let (y, x) = unsafe { (&*yaml, &*xml) };
        let said_yaml = said(y);
        assert_eq!(said_yaml, said(x));
        assert_eq!(text(y.xml_schema_location), "-");
        assert!(text(x.xml_schema_location).ends_with("tcspecial.xsd"));
        assert!(
            said_yaml.iter().any(|l| l.contains("setup=[")),
            "a record list is kept as a list: {said_yaml:#?}"
        );
        assert!(
            !said_yaml.iter().any(|l| l.contains(" inputs=")),
            "nothing the file does not say is added: {said_yaml:#?}"
        );
        // SAFETY: trees tcs_config_parse made, each freed once.
        unsafe {
            tcs_config_free(yaml);
            tcs_config_free(xml);
            tcs_config_free(ptr::null());
        }
    }

    /// What cannot be read is refused, saying why in the user's terms.
    #[test]
    fn what_cannot_be_read_is_refused() {
        let why = parsed("gateways: [", TCS_CONFIG_YAML).expect_err("refused");
        assert!(why.contains("line"), "{why}");
        let why = parsed(&sample("ytcs"), 7).expect_err("refused");
        assert!(why.contains("TCS_CONFIG_YAML"), "{why}");
        let why = parsed(&sample("ytcs"), TCS_CONFIG_XML).expect_err("refused");
        assert!(!why.is_empty());
        let mut file = ptr::null();
        // SAFETY: NULL text, which is refused.
        let read = unsafe { tcs_config_parse(ptr::null(), 0, &mut file) };
        assert_eq!(read, -1);
        let text = CString::new("").expect("no NUL");
        // SAFETY: NULL for where the tree goes, which is refused.
        let read =
            unsafe { tcs_config_parse(text.as_ptr(), 0, ptr::null_mut()) };
        assert_eq!(read, -1);
        // SAFETY: this thread's error buffer, kept terminated.
        let why = unsafe { CStr::from_ptr(tcs_last_error()) };
        assert!(why.to_string_lossy().contains("NULL"), "{why:?}");
    }
}
