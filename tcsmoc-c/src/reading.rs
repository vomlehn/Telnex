//! Reading a configuration or a simulator file through callbacks: the C
//! spelling of `tcsprotocol::graph::handler`'s two sets, YAML's and XML's,
//! and of `tcsprotocol::sim_handler`'s.
//!
//! A C handler is a table of function pointers and a context. [`Calling`]
//! is the Rust handler that stands for it: each of its callbacks puts the
//! parts it is given into the header's structures, calls the C function,
//! and holds what it makes as a [`Held`], which is handed on to the next
//! callback as a pointer or, where the reading stops first, given to the
//! table's `drop`. So the reader, its checks and its messages are
//! tcsprotocol's, and only the spelling is here.
//!
//! What the structures point to -- the strings, and the arrays of them --
//! is held by a [`Said`] for as long as the one call it is made for, which
//! is the header's promise: good only during the call.

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CString};
use std::ptr;

use tcsprotocol::format::ConfigFormat;
use tcsprotocol::graph::handler::{xml, yaml};
use tcsprotocol::graph::{superseded, PartOf, Section};
use tcsprotocol::sim_config::SimConfigFile;
use tcsprotocol::sim_handler::{self, xml as sim_xml, yaml as sim_yaml};
use tcsprotocol::{Scalar, TcsError};

use super::{fail, guard, out_of, text_of, Failed};

thread_local! {
    /// The reason the callback being run gave for refusing the file.
    static REFUSAL: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Gives the reason the callback being run refuses the file.
///
/// # Arguments
///
/// * `why` - The reason, NUL-terminated; NULL, or not UTF-8, is read as
///           no reason given.
///
/// # Safety
///
/// `why` is NULL or points to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn tcs_handler_refuse(why: *const c_char) {
    let said = if why.is_null() {
        None
    } else {
        std::ffi::CStr::from_ptr(why)
            .to_str()
            .ok()
            .map(str::to_string)
    };
    REFUSAL.with(|refusal| *refusal.borrow_mut() = said);
}

/// Says whether a node's attribute is a record list: one a file writes as
/// a list of records, each with fields of its own -- an I2C device's
/// `setup` and `reads` -- and whose entries a node callback is given among
/// its listed attributes, each record as its fields, `register=0x00
/// bytes=2`. tcsprotocol's list of them, so that a program that writes a
/// configuration need not keep a list of its own.
///
/// # Arguments
///
/// * `attribute` - The attribute's name, NUL-terminated.
///
/// # Returns
///
/// 1 for a record list, 0 for any other attribute, and -1 where
/// `attribute` is NULL or not UTF-8, with `tcs_last_error()` saying which.
///
/// # Safety
///
/// `attribute` is NULL or points to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn tcs_is_record_list(attribute: *const c_char) -> c_int {
    guard(-1, || {
        let attribute = text_of(attribute, "the attribute")?;
        Ok(c_int::from(
            tcsprotocol::graph::recorded(attribute).is_some(),
        ))
    })
}

/// Strings, as the header's `tcs_texts`.
#[repr(C)]
pub struct tcs_texts {
    /// Each string.
    pub(crate) items: *const *const c_char,
    /// How many.
    pub(crate) count: usize,
}

/// A name and its value, as the header's `tcs_pair`.
#[repr(C)]
pub struct tcs_pair {
    /// The name.
    pub(crate) key: *const c_char,
    /// The value, as written.
    pub(crate) value: *const c_char,
}

/// Names and values, as the header's `tcs_pairs`.
#[repr(C)]
pub struct tcs_pairs {
    /// Each pair.
    pub(crate) items: *const tcs_pair,
    /// How many.
    pub(crate) count: usize,
}

/// An attribute written as a list, as the header's `tcs_listed`.
#[repr(C)]
pub struct tcs_listed {
    /// The attribute.
    pub(crate) key: *const c_char,
    /// Each value, in the order written.
    pub(crate) values: tcs_texts,
}

/// Listed attributes, as the header's `tcs_listeds`.
#[repr(C)]
pub struct tcs_listeds {
    /// Each listed attribute.
    pub(crate) items: *const tcs_listed,
    /// How many.
    pub(crate) count: usize,
}

/// Handles handed on, as the header's `tcs_handles`.
#[repr(C)]
pub struct tcs_handles {
    /// Each handle.
    items: *const *mut c_void,
    /// How many.
    count: usize,
}

/// Where an element starts, as the header's `tcs_position`.
#[repr(C)]
pub struct tcs_position {
    /// The line, from one.
    line: usize,
    /// The column of its `<`, from one.
    column: usize,
}

impl From<xml::Position> for tcs_position {
    fn from(at: xml::Position) -> Self {
        Self {
            line: at.line,
            column: at.column,
        }
    }
}

/// Numbers a section as the header's `TCS_SECTION_` constants do.
///
/// # Arguments
///
/// * `section` - The section.
///
/// # Returns
///
/// Its number.
pub(crate) fn section_number(section: Section) -> c_int {
    match section {
        Section::Gateway => 0,
        Section::Vehicle => 1,
        Section::Devices => 2,
    }
}

/// A handle's `drop`, as the header's tables have it.
type Drop = Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>;

/// A handle a C callback made, given to the table's `drop` unless it is
/// handed on first.
pub struct Held {
    /// The handle.
    made: *mut c_void,
    /// The table's `drop`.
    drop: Drop,
    /// The handler's context, which `drop` is given.
    context: *mut c_void,
}

impl Held {
    /// Hands the handle on, after which it is whoever's it is given to.
    ///
    /// # Returns
    ///
    /// The handle.
    fn handed(self) -> *mut c_void {
        let made = self.made;
        std::mem::forget(self);
        made
    }
}

impl std::ops::Drop for Held {
    fn drop(&mut self) {
        if let Some(drop) = self.drop {
            if !self.made.is_null() {
                // SAFETY: the handle is the handler's, never handed on, and
                // given to its own drop once.
                unsafe { drop(self.context, self.made) }
            }
        }
    }
}

/// What one call's structures point to, held until the call returns.
///
/// Each string is a `CString` and each array a `Vec`, whose buffers stay
/// where they are as more are added, so a pointer to one stays good for as
/// long as this is.
#[derive(Default)]
pub(crate) struct Said {
    /// The strings.
    strings: Vec<CString>,
    /// The arrays of strings.
    texts: Vec<Vec<*const c_char>>,
    /// The arrays of pairs.
    pairs: Vec<Vec<tcs_pair>>,
    /// The arrays of listed attributes.
    listeds: Vec<Vec<tcs_listed>>,
    /// The arrays of handles.
    handles: Vec<Vec<*mut c_void>>,
}

impl Said {
    /// Holds a string for C.
    ///
    /// # Arguments
    ///
    /// * `text` - The string.
    ///
    /// # Returns
    ///
    /// It, NUL-terminated.
    ///
    /// # Errors
    ///
    /// A message where it holds a NUL, which C would read as its end.
    pub(crate) fn text(&mut self, text: &str) -> yaml::Made<*const c_char> {
        let held = CString::new(text).map_err(|_| {
            format!(
                "\"{}\" holds a NUL character, which a C handler cannot be \
                 given: take it out",
                text.replace('\0', "\\0")
            )
        })?;
        let at = held.as_ptr();
        self.strings.push(held);
        Ok(at)
    }

    /// Holds a string that may be left out.
    ///
    /// # Arguments
    ///
    /// * `text` - The string, or `None`.
    ///
    /// # Returns
    ///
    /// It, or NULL.
    ///
    /// # Errors
    ///
    /// As [`Said::text`].
    pub(crate) fn maybe(
        &mut self,
        text: Option<&str>,
    ) -> yaml::Made<*const c_char> {
        text.map_or(Ok(ptr::null()), |text| self.text(text))
    }

    /// Holds a device's maker for C.
    ///
    /// # Arguments
    ///
    /// * `part` - The maker and part it is written under, or `None` for a
    ///            type that is not hardware.
    ///
    /// # Returns
    ///
    /// The maker, or NULL.
    ///
    /// # Errors
    ///
    /// As [`Said::text`].
    pub(crate) fn maker(
        &mut self,
        part: Option<&PartOf>,
    ) -> yaml::Made<*const c_char> {
        self.maybe(part.map(|part| part.manufacturer.as_str()))
    }

    /// Holds a device's part number for C.
    ///
    /// # Arguments
    ///
    /// * `part` - The maker and part it is written under, or `None` for a
    ///            type that is not hardware.
    ///
    /// # Returns
    ///
    /// The part number, or NULL.
    ///
    /// # Errors
    ///
    /// As [`Said::text`].
    pub(crate) fn part(
        &mut self,
        part: Option<&PartOf>,
    ) -> yaml::Made<*const c_char> {
        self.maybe(part.map(|part| part.part.as_str()))
    }

    /// Holds strings for C.
    ///
    /// # Arguments
    ///
    /// * `texts` - The strings.
    ///
    /// # Returns
    ///
    /// The array of them.
    ///
    /// # Errors
    ///
    /// As [`Said::text`].
    pub(crate) fn texts(&mut self, texts: &[String]) -> yaml::Made<tcs_texts> {
        let held = texts
            .iter()
            .map(|text| self.text(text))
            .collect::<Result<Vec<_>, _>>()?;
        let shown = tcs_texts {
            items: held.as_ptr(),
            count: held.len(),
        };
        self.texts.push(held);
        Ok(shown)
    }

    /// Holds names and values for C.
    ///
    /// # Arguments
    ///
    /// * `pairs` - Each name and its value.
    ///
    /// # Returns
    ///
    /// The array of them.
    ///
    /// # Errors
    ///
    /// As [`Said::text`].
    pub(crate) fn pairs(
        &mut self,
        pairs: &[(String, Scalar)],
    ) -> yaml::Made<tcs_pairs> {
        let held = pairs
            .iter()
            .map(|(key, value)| {
                Ok(tcs_pair {
                    key: self.text(key)?,
                    value: self.text(value.as_str())?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let shown = tcs_pairs {
            items: held.as_ptr(),
            count: held.len(),
        };
        self.pairs.push(held);
        Ok(shown)
    }

    /// Holds listed attributes for C.
    ///
    /// # Arguments
    ///
    /// * `listed` - Each attribute and its values.
    ///
    /// # Returns
    ///
    /// The array of them.
    ///
    /// # Errors
    ///
    /// As [`Said::text`].
    pub(crate) fn listeds(
        &mut self,
        listed: &[(String, Vec<String>)],
    ) -> yaml::Made<tcs_listeds> {
        let held = listed
            .iter()
            .map(|(key, values)| {
                Ok(tcs_listed {
                    key: self.text(key)?,
                    values: self.texts(values)?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let shown = tcs_listeds {
            items: held.as_ptr(),
            count: held.len(),
        };
        self.listeds.push(held);
        Ok(shown)
    }

    /// Hands handles on to C. Done after every string of a call's parts is
    /// held, so that a string refused leaves the handles to be dropped.
    ///
    /// # Arguments
    ///
    /// * `handles` - The handles.
    ///
    /// # Returns
    ///
    /// The array of them, now the callback's.
    pub(crate) fn handles(&mut self, handles: Vec<Held>) -> tcs_handles {
        let held: Vec<*mut c_void> =
            handles.into_iter().map(Held::handed).collect();
        let shown = tcs_handles {
            items: held.as_ptr(),
            count: held.len(),
        };
        self.handles.push(held);
        shown
    }
}

/// A callback, as the header's tables have it, for parts `P`.
type Callback<P> = Option<
    unsafe extern "C" fn(*mut c_void, *const P, *mut *mut c_void) -> c_int,
>;

/// The Rust handler that stands for a C one.
struct Calling<'a, T> {
    /// The table.
    table: &'a T,
    /// The context each callback is given.
    context: *mut c_void,
    /// The table's `drop`.
    drop: Drop,
}

impl<T> Calling<'_, T> {
    /// A handle of NULL: what a callback left out makes.
    ///
    /// # Returns
    ///
    /// The handle.
    fn nothing(&self) -> Held {
        Held {
            made: ptr::null_mut(),
            drop: self.drop,
            context: self.context,
        }
    }

    /// Calls a C callback with its parts.
    ///
    /// # Arguments
    ///
    /// * `callback` - The callback, which is not NULL.
    /// * `parts`    - Its parts.
    ///
    /// # Returns
    ///
    /// What it made.
    ///
    /// # Errors
    ///
    /// The callback refused the file: its reason, or "refused".
    fn call<P>(
        &self,
        callback: unsafe extern "C" fn(
            *mut c_void,
            *const P,
            *mut *mut c_void,
        ) -> c_int,
        parts: &P,
    ) -> yaml::Made<Held> {
        REFUSAL.with(|refusal| refusal.borrow_mut().take());
        let mut made = ptr::null_mut();
        // SAFETY: the table's callbacks are the C handler's, given its
        // context, parts good for the call, and somewhere to write.
        let refused = unsafe { callback(self.context, parts, &mut made) };
        let held = Held {
            made,
            drop: self.drop,
            context: self.context,
        };
        if refused != 0 {
            drop(held);
            let why = REFUSAL.with(|refusal| refusal.borrow_mut().take());
            return Err(why.unwrap_or_else(|| "refused".to_string()));
        }
        Ok(held)
    }

    /// Calls a callback that may be left out, with the parts `parts` makes,
    /// or makes NULL without making them.
    ///
    /// # Arguments
    ///
    /// * `callback` - The callback, or `None`.
    /// * `parts`    - What makes its parts.
    ///
    /// # Returns
    ///
    /// What it made, or NULL.
    ///
    /// # Errors
    ///
    /// As [`Calling::call`], or a string that holds a NUL.
    fn maybe<P>(
        &self,
        callback: Callback<P>,
        parts: impl FnOnce(&mut Said) -> yaml::Made<P>,
    ) -> yaml::Made<Held> {
        let Some(callback) = callback else {
            return Ok(self.nothing());
        };
        let mut said = Said::default();
        let parts = parts(&mut said)?;
        self.call(callback, &parts)
    }
}

/// Reads a handle that may be left out.
///
/// # Arguments
///
/// * `held` - The handle, or `None`.
///
/// # Returns
///
/// It, handed on, or NULL.
fn handed(held: Option<Held>) -> *mut c_void {
    held.map_or(ptr::null_mut(), Held::handed)
}

// ---- YAML -------------------------------------------------------------------

/// The parts of `include`, as the header's `tcs_yaml_include`.
#[repr(C)]
pub struct tcs_yaml_include {
    /// The subdiagram's name.
    subdiagram: *const c_char,
    /// The file.
    path: *const c_char,
}

/// The parts of `exports`, as the header's `tcs_yaml_exports`.
#[repr(C)]
pub struct tcs_yaml_exports {
    /// The `world-in` sequence.
    world_in: tcs_texts,
    /// The `world-out` sequence.
    world_out: tcs_texts,
    /// The `moc-in` sequence.
    moc_in: tcs_texts,
    /// The `moc-out` sequence.
    moc_out: tcs_texts,
}

/// The parts of `setting`, as the header's `tcs_yaml_setting`.
#[repr(C)]
pub struct tcs_yaml_setting {
    /// The key.
    key: *const c_char,
    /// `TCS_YAML_SCALAR` or `TCS_YAML_MAPPING`.
    kind: c_int,
    /// The scalar, or NULL.
    value: *const c_char,
    /// The mapping, or none.
    mapping: tcs_pairs,
}

/// The parts of `group`, as the header's `tcs_yaml_group`.
#[repr(C)]
pub struct tcs_yaml_group {
    /// The name.
    name: *const c_char,
    /// The interval, as written.
    polling_interval: *const c_char,
}

/// The parts of `node`, as the header's `tcs_yaml_node`.
#[repr(C)]
pub struct tcs_yaml_node {
    /// The section's number.
    section: c_int,
    /// Its type.
    node_type: *const c_char,
    /// Its maker, `ti` or `unknown`, for a device; NULL otherwise.
    manufacturer: *const c_char,
    /// Its part number, `ina226` or `unk-1`, for a device; NULL otherwise.
    part: *const c_char,
    /// The datasheet its part's entry gives, or NULL.
    datasheet: *const c_char,
    /// Its name.
    name: *const c_char,
    /// Its group, or NULL.
    group: *const c_char,
    /// Its attributes.
    attributes: tcs_pairs,
    /// Its listed attributes.
    listed: tcs_listeds,
    /// Its `world-out` sequence.
    world_out: tcs_texts,
    /// Its `moc-out` sequence.
    moc_out: tcs_texts,
    /// Its `world-in` sequence.
    world_in: tcs_texts,
    /// Its `moc-in` sequence.
    moc_in: tcs_texts,
}

/// The parts of `typed`, as the header's `tcs_yaml_typed`.
#[repr(C)]
pub struct tcs_yaml_typed {
    /// The section's number.
    section: c_int,
    /// The key, as written.
    key: *const c_char,
    /// The type.
    node_type: *const c_char,
    /// Its nodes' handles.
    nodes: tcs_handles,
}

/// The parts of `command`, as the header's `tcs_yaml_command`.
#[repr(C)]
pub struct tcs_yaml_command {
    /// The gateway node.
    from: *const c_char,
    /// `node.attribute`.
    sets: *const c_char,
}

/// The parts of `placed`, as the header's `tcs_yaml_placed`.
#[repr(C)]
pub struct tcs_yaml_placed {
    /// The node.
    node: *const c_char,
    /// Across.
    x: i32,
    /// Down.
    y: i32,
}

/// The parts of `aside`, as the header's `tcs_yaml_aside`.
#[repr(C)]
pub struct tcs_yaml_aside {
    /// The node.
    node: *const c_char,
    /// The concern.
    concern: *const c_char,
}

/// The parts of `editor`, as the header's `tcs_yaml_editor`.
#[repr(C)]
pub struct tcs_yaml_editor {
    /// The places' handles.
    nodes: tcs_handles,
    /// The concerns' handles.
    set_aside: tcs_handles,
}

/// The parts of `file`, as the header's `tcs_yaml_file`.
#[repr(C)]
pub struct tcs_yaml_file {
    /// The description, or NULL.
    description: *const c_char,
    /// The includes' handles.
    include: tcs_handles,
    /// The exports' handle, or NULL.
    exports: *mut c_void,
    /// Whether the file has a `tcspecial` section.
    has_tcspecial: c_int,
    /// Its entries' handles.
    tcspecial: tcs_handles,
    /// The groups' handles.
    device_groups: tcs_handles,
    /// The `gateways` types' handles.
    gateways: tcs_handles,
    /// The `vehicle` types' handles.
    vehicle: tcs_handles,
    /// The `devices` types' handles.
    devices: tcs_handles,
    /// The commands' handles.
    commands: tcs_handles,
    /// The editor's handle, or NULL.
    editor: *mut c_void,
}

/// A YAML handler, as the header's `tcs_yaml_handler`.
#[repr(C)]
pub struct tcs_yaml_handler {
    /// An include.
    include: Callback<tcs_yaml_include>,
    /// The exports.
    exports: Callback<tcs_yaml_exports>,
    /// An entry of `tcspecial`.
    setting: Callback<tcs_yaml_setting>,
    /// A device group.
    group: Callback<tcs_yaml_group>,
    /// A node.
    node: Callback<tcs_yaml_node>,
    /// A type's entry.
    typed: Callback<tcs_yaml_typed>,
    /// A command binding.
    command: Callback<tcs_yaml_command>,
    /// A node's place.
    placed: Callback<tcs_yaml_placed>,
    /// A concern set aside.
    aside: Callback<tcs_yaml_aside>,
    /// The editor's section.
    editor: Callback<tcs_yaml_editor>,
    /// The file.
    file: Callback<tcs_yaml_file>,
    /// Frees a handle never handed on.
    drop: Drop,
}

impl yaml::Handler for Calling<'_, tcs_yaml_handler> {
    type Include = Held;
    type Exports = Held;
    type Setting = Held;
    type Group = Held;
    type Node = Held;
    type Typed = Held;
    type Command = Held;
    type Placed = Held;
    type Aside = Held;
    type Editor = Held;
    type File = Held;

    fn include(&mut self, parts: yaml::IncludeParts) -> yaml::Made<Held> {
        self.maybe(self.table.include, |said| {
            Ok(tcs_yaml_include {
                subdiagram: said.text(&parts.subdiagram)?,
                path: said.text(&parts.path)?,
            })
        })
    }

    fn exports(&mut self, parts: yaml::ExportsParts) -> yaml::Made<Held> {
        self.maybe(self.table.exports, |said| {
            Ok(tcs_yaml_exports {
                world_in: said.texts(&parts.world_in)?,
                world_out: said.texts(&parts.world_out)?,
                moc_in: said.texts(&parts.moc_in)?,
                moc_out: said.texts(&parts.moc_out)?,
            })
        })
    }

    fn setting(&mut self, parts: yaml::SettingParts) -> yaml::Made<Held> {
        self.maybe(self.table.setting, |said| {
            let key = said.text(&parts.key)?;
            Ok(match &parts.value {
                yaml::Setting::Scalar(value) => tcs_yaml_setting {
                    key,
                    kind: 0,
                    value: said.text(value.as_str())?,
                    mapping: said.pairs(&[])?,
                },
                yaml::Setting::Mapping(pairs) => tcs_yaml_setting {
                    key,
                    kind: 1,
                    value: ptr::null(),
                    mapping: said.pairs(pairs)?,
                },
            })
        })
    }

    fn group(&mut self, parts: yaml::GroupParts) -> yaml::Made<Held> {
        self.maybe(self.table.group, |said| {
            Ok(tcs_yaml_group {
                name: said.text(&parts.name)?,
                polling_interval: said.text(&parts.polling_interval)?,
            })
        })
    }

    fn node(&mut self, parts: yaml::NodeParts) -> yaml::Made<Held> {
        self.maybe(self.table.node, |said| {
            Ok(tcs_yaml_node {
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
        })
    }

    fn typed(&mut self, parts: yaml::TypedParts<Self>) -> yaml::Made<Held> {
        self.maybe(self.table.typed, |said| {
            Ok(tcs_yaml_typed {
                section: section_number(parts.section),
                key: said.text(&parts.key)?,
                node_type: said.text(&parts.node_type)?,
                nodes: said.handles(parts.nodes),
            })
        })
    }

    fn command(&mut self, parts: yaml::CommandParts) -> yaml::Made<Held> {
        self.maybe(self.table.command, |said| {
            Ok(tcs_yaml_command {
                from: said.text(&parts.from)?,
                sets: said.text(&parts.sets)?,
            })
        })
    }

    fn placed(&mut self, parts: yaml::PlacedParts) -> yaml::Made<Held> {
        self.maybe(self.table.placed, |said| {
            Ok(tcs_yaml_placed {
                node: said.text(&parts.node)?,
                x: parts.x,
                y: parts.y,
            })
        })
    }

    fn aside(&mut self, parts: yaml::AsideParts) -> yaml::Made<Held> {
        self.maybe(self.table.aside, |said| {
            Ok(tcs_yaml_aside {
                node: said.text(&parts.node)?,
                concern: said.text(&parts.concern)?,
            })
        })
    }

    fn editor(&mut self, parts: yaml::EditorParts<Self>) -> yaml::Made<Held> {
        self.maybe(self.table.editor, |said| {
            Ok(tcs_yaml_editor {
                nodes: said.handles(parts.nodes),
                set_aside: said.handles(parts.set_aside),
            })
        })
    }

    fn file(&mut self, parts: yaml::FileParts<Self>) -> yaml::Made<Held> {
        self.maybe(self.table.file, |said| {
            let description = said.maybe(parts.description.as_deref())?;
            let has_tcspecial = c_int::from(parts.tcspecial.is_some());
            Ok(tcs_yaml_file {
                description,
                include: said.handles(parts.include),
                exports: handed(parts.exports),
                has_tcspecial,
                tcspecial: said.handles(parts.tcspecial.unwrap_or_default()),
                device_groups: said.handles(parts.device_groups),
                gateways: said.handles(parts.gateways),
                vehicle: said.handles(parts.vehicle),
                devices: said.handles(parts.devices),
                commands: said.handles(parts.commands),
                editor: handed(parts.editor),
            })
        })
    }
}

/// Reads the arguments every parse takes.
///
/// # Arguments
///
/// * `text`    - The file's text.
/// * `handler` - The table.
/// * `file`    - Where the file's handle goes.
///
/// # Returns
///
/// The text, the table and where the handle goes.
///
/// # Errors
///
/// `Failed` where any is NULL, or the text is not UTF-8.
///
/// # Safety
///
/// As the parse functions.
unsafe fn arguments<'a, T>(
    text: *const c_char,
    handler: *const T,
    file: *mut *mut c_void,
) -> Result<(&'a str, &'a T, &'a mut *mut c_void), Failed> {
    let text = text_of(text, "the text")?;
    let table = handler
        .as_ref()
        .ok_or_else(|| fail("the handler is NULL"))?;
    let file = out_of(file, "where the file's handle goes")?;
    Ok((text, table, file))
}

/// Reads a YAML configuration's text through a C handler.
///
/// # Arguments
///
/// * `text`    - The file's text, NUL-terminated.
/// * `handler` - The callbacks.
/// * `context` - What each callback is given first.
/// * `file`    - Where the file callback's handle is written.
///
/// # Returns
///
/// 0, or -1 with the reason left for `tcs_last_error`.
///
/// # Safety
///
/// `text` NULL or a NUL-terminated string; `handler` NULL or a table whose
/// callbacks are NULL or keep the header's conventions; `file` NULL or
/// writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_yaml_parse(
    text: *const c_char,
    handler: *const tcs_yaml_handler,
    context: *mut c_void,
    file: *mut *mut c_void,
) -> c_int {
    guard(-1, || {
        let (text, table, file) = arguments(text, handler, file)?;
        let mut calling = Calling {
            table,
            context,
            drop: table.drop,
        };
        if let Some(why) = superseded(text, ConfigFormat::Yaml) {
            return Err(fail(TcsError::Config(why)));
        }
        // Allocates: the reading of a file, for a station starting.
        let made = yaml::parse(text, &mut calling).map_err(fail)?;
        *file = made.handed();
        Ok(0)
    })
}

// ---- XML --------------------------------------------------------------------

/// The parts of `include`, as the header's `tcs_xml_include`.
#[repr(C)]
pub struct tcs_xml_include {
    /// The `name` attribute.
    name: *const c_char,
    /// The `path` attribute.
    path: *const c_char,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `exports`, as the header's `tcs_xml_exports`.
#[repr(C)]
pub struct tcs_xml_exports {
    /// Each `<world-in>`'s text.
    world_in: tcs_texts,
    /// Each `<world-out>`'s text.
    world_out: tcs_texts,
    /// Each `<moc-in>`'s text.
    moc_in: tcs_texts,
    /// Each `<moc-out>`'s text.
    moc_out: tcs_texts,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `setting`, as the header's `tcs_xml_setting`.
#[repr(C)]
pub struct tcs_xml_setting {
    /// The element's name.
    element: *const c_char,
    /// `TCS_XML_TEXT` or `TCS_XML_ELEMENTS`.
    kind: c_int,
    /// The text, or NULL.
    value: *const c_char,
    /// The elements, or none.
    elements: tcs_pairs,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `group`, as the header's `tcs_xml_group`.
#[repr(C)]
pub struct tcs_xml_group {
    /// The `<name>`'s text.
    name: *const c_char,
    /// The `<polling_interval>`'s text.
    polling_interval: *const c_char,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `node`, as the header's `tcs_xml_node`.
#[repr(C)]
pub struct tcs_xml_node {
    /// The section's number.
    section: c_int,
    /// Its type.
    node_type: *const c_char,
    /// Its maker, `ti` or `unknown`, for a device; NULL otherwise.
    manufacturer: *const c_char,
    /// Its part number, `ina226` or `unk-1`, for a device; NULL otherwise.
    part: *const c_char,
    /// The datasheet its part's entry gives, or NULL.
    datasheet: *const c_char,
    /// Its name.
    name: *const c_char,
    /// Its group, or NULL.
    group: *const c_char,
    /// Its attributes.
    attributes: tcs_pairs,
    /// Its listed attributes.
    listed: tcs_listeds,
    /// Each `<world-out>`'s text.
    world_out: tcs_texts,
    /// Each `<moc-out>`'s text.
    moc_out: tcs_texts,
    /// Each `<world-in>`'s text.
    world_in: tcs_texts,
    /// Each `<moc-in>`'s text.
    moc_in: tcs_texts,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `typed`, as the header's `tcs_xml_typed`.
#[repr(C)]
pub struct tcs_xml_typed {
    /// The section's number.
    section: c_int,
    /// The type.
    name: *const c_char,
    /// Its nodes' handles.
    nodes: tcs_handles,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `command`, as the header's `tcs_xml_command`.
#[repr(C)]
pub struct tcs_xml_command {
    /// The `<from>`'s text.
    from: *const c_char,
    /// The `<sets>`'s text.
    sets: *const c_char,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `placed`, as the header's `tcs_xml_placed`.
#[repr(C)]
pub struct tcs_xml_placed {
    /// The `name` attribute.
    name: *const c_char,
    /// The `x` attribute.
    x: i32,
    /// The `y` attribute.
    y: i32,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `aside`, as the header's `tcs_xml_aside`.
#[repr(C)]
pub struct tcs_xml_aside {
    /// The `name` attribute.
    name: *const c_char,
    /// The `concern` attribute.
    concern: *const c_char,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `editor`, as the header's `tcs_xml_editor`.
#[repr(C)]
pub struct tcs_xml_editor {
    /// The places' handles.
    nodes: tcs_handles,
    /// The concerns' handles.
    set_aside: tcs_handles,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `file`, as the header's `tcs_xml_file`.
#[repr(C)]
pub struct tcs_xml_file {
    /// The `xmlns:xsi` attribute, or NULL.
    xml_schema_namespace: *const c_char,
    /// The `xsi:noNamespaceSchemaLocation` attribute, or NULL.
    xml_schema_location: *const c_char,
    /// The description, or NULL.
    description: *const c_char,
    /// The includes' handles.
    include: tcs_handles,
    /// The exports' handle, or NULL.
    exports: *mut c_void,
    /// Whether the file has `<tcspecial>`.
    has_tcspecial: c_int,
    /// Its elements' handles.
    tcspecial: tcs_handles,
    /// The groups' handles.
    device_groups: tcs_handles,
    /// The `<gateways>` types' handles.
    gateways: tcs_handles,
    /// The `<vehicle>` types' handles.
    vehicle: tcs_handles,
    /// The `<devices>` types' handles.
    devices: tcs_handles,
    /// The commands' handles.
    commands: tcs_handles,
    /// The editor's handle, or NULL.
    editor: *mut c_void,
    /// Where `<configuration>` starts.
    at: tcs_position,
}

/// An XML handler, as the header's `tcs_xml_handler`.
#[repr(C)]
pub struct tcs_xml_handler {
    /// An include.
    include: Callback<tcs_xml_include>,
    /// The exports.
    exports: Callback<tcs_xml_exports>,
    /// An element of `<tcspecial>`.
    setting: Callback<tcs_xml_setting>,
    /// A device group.
    group: Callback<tcs_xml_group>,
    /// A node.
    node: Callback<tcs_xml_node>,
    /// A `<type>`.
    typed: Callback<tcs_xml_typed>,
    /// A command binding.
    command: Callback<tcs_xml_command>,
    /// A node's place.
    placed: Callback<tcs_xml_placed>,
    /// A concern set aside.
    aside: Callback<tcs_xml_aside>,
    /// The editor's section.
    editor: Callback<tcs_xml_editor>,
    /// The file.
    file: Callback<tcs_xml_file>,
    /// Frees a handle never handed on.
    drop: Drop,
}

impl xml::Handler for Calling<'_, tcs_xml_handler> {
    type Include = Held;
    type Exports = Held;
    type Setting = Held;
    type Group = Held;
    type Node = Held;
    type Typed = Held;
    type Command = Held;
    type Placed = Held;
    type Aside = Held;
    type Editor = Held;
    type File = Held;

    fn include(&mut self, parts: xml::IncludeParts) -> xml::Made<Held> {
        self.maybe(self.table.include, |said| {
            Ok(tcs_xml_include {
                name: said.text(&parts.name)?,
                path: said.text(&parts.path)?,
                at: parts.at.into(),
            })
        })
    }

    fn exports(&mut self, parts: xml::ExportsParts) -> xml::Made<Held> {
        self.maybe(self.table.exports, |said| {
            Ok(tcs_xml_exports {
                world_in: said.texts(&parts.world_in)?,
                world_out: said.texts(&parts.world_out)?,
                moc_in: said.texts(&parts.moc_in)?,
                moc_out: said.texts(&parts.moc_out)?,
                at: parts.at.into(),
            })
        })
    }

    fn setting(&mut self, parts: xml::SettingParts) -> xml::Made<Held> {
        self.maybe(self.table.setting, |said| {
            let element = said.text(&parts.element)?;
            Ok(match &parts.value {
                xml::Setting::Text(value) => tcs_xml_setting {
                    element,
                    kind: 0,
                    value: said.text(value.as_str())?,
                    elements: said.pairs(&[])?,
                    at: parts.at.into(),
                },
                xml::Setting::Elements(pairs) => tcs_xml_setting {
                    element,
                    kind: 1,
                    value: ptr::null(),
                    elements: said.pairs(pairs)?,
                    at: parts.at.into(),
                },
            })
        })
    }

    fn group(&mut self, parts: xml::GroupParts) -> xml::Made<Held> {
        self.maybe(self.table.group, |said| {
            Ok(tcs_xml_group {
                name: said.text(&parts.name)?,
                polling_interval: said.text(&parts.polling_interval)?,
                at: parts.at.into(),
            })
        })
    }

    fn node(&mut self, parts: xml::NodeParts) -> xml::Made<Held> {
        self.maybe(self.table.node, |said| {
            Ok(tcs_xml_node {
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
                at: parts.at.into(),
            })
        })
    }

    fn typed(&mut self, parts: xml::TypedParts<Self>) -> xml::Made<Held> {
        self.maybe(self.table.typed, |said| {
            Ok(tcs_xml_typed {
                section: section_number(parts.section),
                name: said.text(&parts.name)?,
                nodes: said.handles(parts.nodes),
                at: parts.at.into(),
            })
        })
    }

    fn command(&mut self, parts: xml::CommandParts) -> xml::Made<Held> {
        self.maybe(self.table.command, |said| {
            Ok(tcs_xml_command {
                from: said.text(&parts.from)?,
                sets: said.text(&parts.sets)?,
                at: parts.at.into(),
            })
        })
    }

    fn placed(&mut self, parts: xml::PlacedParts) -> xml::Made<Held> {
        self.maybe(self.table.placed, |said| {
            Ok(tcs_xml_placed {
                name: said.text(&parts.name)?,
                x: parts.x,
                y: parts.y,
                at: parts.at.into(),
            })
        })
    }

    fn aside(&mut self, parts: xml::AsideParts) -> xml::Made<Held> {
        self.maybe(self.table.aside, |said| {
            Ok(tcs_xml_aside {
                name: said.text(&parts.name)?,
                concern: said.text(&parts.concern)?,
                at: parts.at.into(),
            })
        })
    }

    fn editor(&mut self, parts: xml::EditorParts<Self>) -> xml::Made<Held> {
        self.maybe(self.table.editor, |said| {
            Ok(tcs_xml_editor {
                nodes: said.handles(parts.nodes),
                set_aside: said.handles(parts.set_aside),
                at: parts.at.into(),
            })
        })
    }

    fn file(&mut self, parts: xml::FileParts<Self>) -> xml::Made<Held> {
        self.maybe(self.table.file, |said| {
            let xml_schema_namespace =
                said.maybe(parts.xml_schema_namespace.as_deref())?;
            let xml_schema_location =
                said.maybe(parts.xml_schema_location.as_deref())?;
            let description = said.maybe(parts.description.as_deref())?;
            let has_tcspecial = c_int::from(parts.tcspecial.is_some());
            Ok(tcs_xml_file {
                xml_schema_namespace,
                xml_schema_location,
                description,
                include: said.handles(parts.include),
                exports: handed(parts.exports),
                has_tcspecial,
                tcspecial: said.handles(parts.tcspecial.unwrap_or_default()),
                device_groups: said.handles(parts.device_groups),
                gateways: said.handles(parts.gateways),
                vehicle: said.handles(parts.vehicle),
                devices: said.handles(parts.devices),
                commands: said.handles(parts.commands),
                editor: handed(parts.editor),
                at: parts.at.into(),
            })
        })
    }
}

/// Reads an XML configuration's text through a C handler.
///
/// # Arguments
///
/// * `text`    - The file's text, NUL-terminated.
/// * `handler` - The callbacks.
/// * `context` - What each callback is given first.
/// * `file`    - Where the file callback's handle is written.
///
/// # Returns
///
/// 0, or -1 with the reason left for `tcs_last_error`.
///
/// # Safety
///
/// As [`tcs_yaml_parse`].
#[no_mangle]
pub unsafe extern "C" fn tcs_xml_parse(
    text: *const c_char,
    handler: *const tcs_xml_handler,
    context: *mut c_void,
    file: *mut *mut c_void,
) -> c_int {
    guard(-1, || {
        let (text, table, file) = arguments(text, handler, file)?;
        let mut calling = Calling {
            table,
            context,
            drop: table.drop,
        };
        if let Some(why) = superseded(text, ConfigFormat::Xml) {
            return Err(fail(TcsError::Config(why)));
        }
        // Allocates: the reading of a file, for a station starting.
        let made = xml::parse(text, &mut calling).map_err(fail)?;
        *file = made.handed();
        Ok(0)
    })
}

// ---- A simulator file -------------------------------------------------------

/// Numbers a section of settings as the header's `TCS_SETTINGS_` constants
/// do.
///
/// # Arguments
///
/// * `section` - The section.
///
/// # Returns
///
/// Its number.
fn settings_number(section: sim_handler::Settings) -> c_int {
    match section {
        sim_handler::Settings::Tcspecial => 0,
        sim_handler::Settings::TcsSim => 1,
        sim_handler::Settings::Gateway => 2,
    }
}

/// The parts of `settings`, as the header's `tcs_sim_yaml_settings`.
#[repr(C)]
pub struct tcs_sim_yaml_settings {
    /// The section's number.
    section: c_int,
    /// Its settings.
    settings: tcs_pairs,
}

/// The parts of `group`, as the header's `tcs_sim_yaml_group`.
#[repr(C)]
pub struct tcs_sim_yaml_group {
    /// Its name.
    name: *const c_char,
    /// Its settings.
    settings: tcs_pairs,
}

/// The parts of `device`, as the header's `tcs_sim_yaml_device`.
#[repr(C)]
pub struct tcs_sim_yaml_device {
    /// Its type.
    device_type: *const c_char,
    /// Its maker, `ti` or `unknown`, for a device; NULL otherwise.
    manufacturer: *const c_char,
    /// Its part number, `ina226` or `unk-1`, for a device; NULL otherwise.
    part: *const c_char,
    /// Its name.
    name: *const c_char,
    /// Its settings.
    settings: tcs_pairs,
}

/// The parts of `device_type`, as the header's
/// `tcs_sim_yaml_device_type`.
#[repr(C)]
pub struct tcs_sim_yaml_device_type {
    /// The key, as written.
    key: *const c_char,
    /// The type.
    device_type: *const c_char,
    /// Its devices' handles.
    devices: tcs_handles,
}

/// The parts of `component`, as the header's `tcs_sim_yaml_component`.
#[repr(C)]
pub struct tcs_sim_yaml_component {
    /// Its type.
    component_type: *const c_char,
    /// Its name.
    name: *const c_char,
    /// Its settings.
    settings: tcs_pairs,
}

/// The parts of `component_type`, as the header's
/// `tcs_sim_yaml_component_type`.
#[repr(C)]
pub struct tcs_sim_yaml_component_type {
    /// The key, as written.
    key: *const c_char,
    /// The type.
    component_type: *const c_char,
    /// Its components' handles.
    components: tcs_handles,
}

/// The parts of `connection`, as the header's `tcs_sim_yaml_connection`.
#[repr(C)]
pub struct tcs_sim_yaml_connection {
    /// The output.
    from: *const c_char,
    /// The input.
    to: *const c_char,
}

/// The parts of `world`, as the header's `tcs_sim_yaml_world`.
#[repr(C)]
pub struct tcs_sim_yaml_world {
    /// The ambient temperature, or NULL.
    ambient_temp: *const c_char,
    /// The types' handles.
    components: tcs_handles,
    /// The connections' handles.
    connections: tcs_handles,
}

/// The parts of `placed`, as the header's `tcs_sim_yaml_placed`.
#[repr(C)]
pub struct tcs_sim_yaml_placed {
    /// The component.
    node: *const c_char,
    /// Across.
    x: i32,
    /// Down.
    y: i32,
}

/// The parts of `page`, as the header's `tcs_sim_yaml_page`.
#[repr(C)]
pub struct tcs_sim_yaml_page {
    /// The subdiagram.
    subdiagram: *const c_char,
    /// The components drawn on its page.
    components: tcs_texts,
}

/// The parts of `editor`, as the header's `tcs_sim_yaml_editor`.
#[repr(C)]
pub struct tcs_sim_yaml_editor {
    /// The places' handles.
    nodes: tcs_handles,
    /// The pages' handles.
    pages: tcs_handles,
}

/// The parts of `file`, as the header's `tcs_sim_yaml_file`.
#[repr(C)]
pub struct tcs_sim_yaml_file {
    /// The description, or NULL.
    description: *const c_char,
    /// The `tcspecial` section's handle, or NULL.
    tcspecial: *mut c_void,
    /// The `tcs-sim` section's handle, or NULL.
    tcs_sim: *mut c_void,
    /// The `gateway` section's handle, or NULL.
    gateway: *mut c_void,
    /// The world's handle, or NULL.
    world: *mut c_void,
    /// The groups' handles.
    groups: tcs_handles,
    /// The types' handles.
    devices: tcs_handles,
    /// The editor's handle, or NULL.
    editor: *mut c_void,
}

/// A YAML simulator file's handler, as the header's
/// `tcs_sim_yaml_handler`.
#[repr(C)]
pub struct tcs_sim_yaml_handler {
    /// A section of settings.
    settings: Callback<tcs_sim_yaml_settings>,
    /// A group.
    group: Callback<tcs_sim_yaml_group>,
    /// A simulated device.
    device: Callback<tcs_sim_yaml_device>,
    /// A type's devices.
    device_type: Callback<tcs_sim_yaml_device_type>,
    /// A physical component.
    component: Callback<tcs_sim_yaml_component>,
    /// A type's components.
    component_type: Callback<tcs_sim_yaml_component_type>,
    /// A connection.
    connection: Callback<tcs_sim_yaml_connection>,
    /// The world.
    world: Callback<tcs_sim_yaml_world>,
    /// A component's place.
    placed: Callback<tcs_sim_yaml_placed>,
    /// A page.
    page: Callback<tcs_sim_yaml_page>,
    /// The editor's section.
    editor: Callback<tcs_sim_yaml_editor>,
    /// The file.
    file: Callback<tcs_sim_yaml_file>,
    /// Frees a handle never handed on.
    drop: Drop,
}

impl sim_yaml::Handler for Calling<'_, tcs_sim_yaml_handler> {
    type Settings = Held;
    type Group = Held;
    type Device = Held;
    type DeviceType = Held;
    type Component = Held;
    type ComponentType = Held;
    type Connection = Held;
    type World = Held;
    type Placed = Held;
    type Page = Held;
    type Editor = Held;
    type File = Held;

    fn settings(
        &mut self,
        parts: sim_yaml::SettingsParts,
    ) -> sim_yaml::Made<Held> {
        self.maybe(self.table.settings, |said| {
            Ok(tcs_sim_yaml_settings {
                section: settings_number(parts.section),
                settings: said.pairs(&parts.settings)?,
            })
        })
    }

    fn group(&mut self, parts: sim_yaml::GroupParts) -> sim_yaml::Made<Held> {
        self.maybe(self.table.group, |said| {
            Ok(tcs_sim_yaml_group {
                name: said.text(&parts.name)?,
                settings: said.pairs(&parts.settings)?,
            })
        })
    }

    fn device(&mut self, parts: sim_yaml::DeviceParts) -> sim_yaml::Made<Held> {
        self.maybe(self.table.device, |said| {
            Ok(tcs_sim_yaml_device {
                device_type: said.text(&parts.device_type)?,
                manufacturer: said.maker(parts.part.as_ref())?,
                part: said.part(parts.part.as_ref())?,
                name: said.text(&parts.name)?,
                settings: said.pairs(&parts.settings)?,
            })
        })
    }

    fn device_type(
        &mut self,
        parts: sim_yaml::DeviceTypeParts<Self>,
    ) -> sim_yaml::Made<Held> {
        self.maybe(self.table.device_type, |said| {
            Ok(tcs_sim_yaml_device_type {
                key: said.text(&parts.key)?,
                device_type: said.text(&parts.device_type)?,
                devices: said.handles(parts.devices),
            })
        })
    }

    fn component(
        &mut self,
        parts: sim_yaml::ComponentParts,
    ) -> sim_yaml::Made<Held> {
        self.maybe(self.table.component, |said| {
            Ok(tcs_sim_yaml_component {
                component_type: said.text(&parts.component_type)?,
                name: said.text(&parts.name)?,
                settings: said.pairs(&parts.settings)?,
            })
        })
    }

    fn component_type(
        &mut self,
        parts: sim_yaml::ComponentTypeParts<Self>,
    ) -> sim_yaml::Made<Held> {
        self.maybe(self.table.component_type, |said| {
            Ok(tcs_sim_yaml_component_type {
                key: said.text(&parts.key)?,
                component_type: said.text(&parts.component_type)?,
                components: said.handles(parts.components),
            })
        })
    }

    fn connection(
        &mut self,
        parts: sim_yaml::ConnectionParts,
    ) -> sim_yaml::Made<Held> {
        self.maybe(self.table.connection, |said| {
            Ok(tcs_sim_yaml_connection {
                from: said.text(&parts.from)?,
                to: said.text(&parts.to)?,
            })
        })
    }

    fn world(
        &mut self,
        parts: sim_yaml::WorldParts<Self>,
    ) -> sim_yaml::Made<Held> {
        self.maybe(self.table.world, |said| {
            let ambient_temp = said.maybe(parts.ambient_temp.as_deref())?;
            Ok(tcs_sim_yaml_world {
                ambient_temp,
                components: said.handles(parts.components),
                connections: said.handles(parts.connections),
            })
        })
    }

    fn placed(&mut self, parts: sim_yaml::PlacedParts) -> sim_yaml::Made<Held> {
        self.maybe(self.table.placed, |said| {
            Ok(tcs_sim_yaml_placed {
                node: said.text(&parts.node)?,
                x: parts.x,
                y: parts.y,
            })
        })
    }

    fn page(&mut self, parts: sim_yaml::PageParts) -> sim_yaml::Made<Held> {
        self.maybe(self.table.page, |said| {
            Ok(tcs_sim_yaml_page {
                subdiagram: said.text(&parts.subdiagram)?,
                components: said.texts(&parts.components)?,
            })
        })
    }

    fn editor(
        &mut self,
        parts: sim_yaml::EditorParts<Self>,
    ) -> sim_yaml::Made<Held> {
        self.maybe(self.table.editor, |said| {
            Ok(tcs_sim_yaml_editor {
                nodes: said.handles(parts.nodes),
                pages: said.handles(parts.pages),
            })
        })
    }

    fn file(
        &mut self,
        parts: sim_yaml::FileParts<Self>,
    ) -> sim_yaml::Made<Held> {
        self.maybe(self.table.file, |said| {
            let description = said.maybe(parts.description.as_deref())?;
            Ok(tcs_sim_yaml_file {
                description,
                tcspecial: handed(parts.tcspecial),
                tcs_sim: handed(parts.tcs_sim),
                gateway: handed(parts.gateway),
                world: handed(parts.world),
                groups: said.handles(parts.groups),
                devices: said.handles(parts.devices),
                editor: handed(parts.editor),
            })
        })
    }
}

/// Reads a YAML simulator file's text through a C handler.
///
/// # Arguments
///
/// * `text`    - The file's text, NUL-terminated.
/// * `handler` - The callbacks.
/// * `context` - What each callback is given first.
/// * `file`    - Where the file callback's handle is written.
///
/// # Returns
///
/// 0, or -1 with the reason left for `tcs_last_error`.
///
/// # Safety
///
/// As [`tcs_yaml_parse`].
#[no_mangle]
pub unsafe extern "C" fn tcs_sim_yaml_parse(
    text: *const c_char,
    handler: *const tcs_sim_yaml_handler,
    context: *mut c_void,
    file: *mut *mut c_void,
) -> c_int {
    guard(-1, || {
        let (text, table, file) = arguments(text, handler, file)?;
        let mut calling = Calling {
            table,
            context,
            drop: table.drop,
        };
        // Allocates: the reading of a file, for a station starting.
        if let Some(why) = SimConfigFile::superseded(text, ConfigFormat::Yaml) {
            return Err(fail(TcsError::Config(why)));
        }
        let made = sim_yaml::parse(text, &mut calling).map_err(fail)?;
        *file = made.handed();
        Ok(0)
    })
}

/// The parts of `settings`, as the header's `tcs_sim_xml_settings`.
#[repr(C)]
pub struct tcs_sim_xml_settings {
    /// The section's number.
    section: c_int,
    /// Its settings.
    settings: tcs_pairs,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `group`, as the header's `tcs_sim_xml_group`.
#[repr(C)]
pub struct tcs_sim_xml_group {
    /// Its name.
    name: *const c_char,
    /// Its settings.
    settings: tcs_pairs,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `device`, as the header's `tcs_sim_xml_device`.
#[repr(C)]
pub struct tcs_sim_xml_device {
    /// Its type.
    device_type: *const c_char,
    /// Its maker, `ti` or `unknown`, for a device; NULL otherwise.
    manufacturer: *const c_char,
    /// Its part number, `ina226` or `unk-1`, for a device; NULL otherwise.
    part: *const c_char,
    /// Its name.
    name: *const c_char,
    /// Its settings.
    settings: tcs_pairs,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `device_type`, as the header's `tcs_sim_xml_device_type`.
#[repr(C)]
pub struct tcs_sim_xml_device_type {
    /// The type.
    name: *const c_char,
    /// Its devices' handles.
    devices: tcs_handles,
    /// Where it starts.
    at: tcs_position,
}

/// The parts of `file`, as the header's `tcs_sim_xml_file`.
#[repr(C)]
pub struct tcs_sim_xml_file {
    /// The `xmlns:xsi` attribute, or NULL.
    xml_schema_namespace: *const c_char,
    /// The `xsi:noNamespaceSchemaLocation` attribute, or NULL.
    xml_schema_location: *const c_char,
    /// The description, or NULL.
    description: *const c_char,
    /// The `<tcspecial>` section's handle, or NULL.
    tcspecial: *mut c_void,
    /// The `<tcs-sim>` section's handle, or NULL.
    tcs_sim: *mut c_void,
    /// The `<gateway>` section's handle, or NULL.
    gateway: *mut c_void,
    /// The groups' handles.
    groups: tcs_handles,
    /// The types' handles.
    devices: tcs_handles,
    /// Where `<simulator>` starts.
    at: tcs_position,
}

/// An XML simulator file's handler, as the header's `tcs_sim_xml_handler`.
#[repr(C)]
pub struct tcs_sim_xml_handler {
    /// A section of settings.
    settings: Callback<tcs_sim_xml_settings>,
    /// A group.
    group: Callback<tcs_sim_xml_group>,
    /// A simulated device.
    device: Callback<tcs_sim_xml_device>,
    /// A type's devices.
    device_type: Callback<tcs_sim_xml_device_type>,
    /// The file.
    file: Callback<tcs_sim_xml_file>,
    /// Frees a handle never handed on.
    drop: Drop,
}

impl sim_xml::Handler for Calling<'_, tcs_sim_xml_handler> {
    type Settings = Held;
    type Group = Held;
    type Device = Held;
    type DeviceType = Held;
    type File = Held;

    fn settings(
        &mut self,
        parts: sim_xml::SettingsParts,
    ) -> sim_xml::Made<Held> {
        self.maybe(self.table.settings, |said| {
            Ok(tcs_sim_xml_settings {
                section: settings_number(parts.section),
                settings: said.pairs(&parts.settings)?,
                at: parts.at.into(),
            })
        })
    }

    fn group(&mut self, parts: sim_xml::GroupParts) -> sim_xml::Made<Held> {
        self.maybe(self.table.group, |said| {
            Ok(tcs_sim_xml_group {
                name: said.text(&parts.name)?,
                settings: said.pairs(&parts.settings)?,
                at: parts.at.into(),
            })
        })
    }

    fn device(&mut self, parts: sim_xml::DeviceParts) -> sim_xml::Made<Held> {
        self.maybe(self.table.device, |said| {
            Ok(tcs_sim_xml_device {
                device_type: said.text(&parts.device_type)?,
                manufacturer: said.maker(parts.part.as_ref())?,
                part: said.part(parts.part.as_ref())?,
                name: said.text(&parts.name)?,
                settings: said.pairs(&parts.settings)?,
                at: parts.at.into(),
            })
        })
    }

    fn device_type(
        &mut self,
        parts: sim_xml::DeviceTypeParts<Self>,
    ) -> sim_xml::Made<Held> {
        self.maybe(self.table.device_type, |said| {
            Ok(tcs_sim_xml_device_type {
                name: said.text(&parts.name)?,
                devices: said.handles(parts.devices),
                at: parts.at.into(),
            })
        })
    }

    fn file(&mut self, parts: sim_xml::FileParts<Self>) -> sim_xml::Made<Held> {
        self.maybe(self.table.file, |said| {
            let xml_schema_namespace =
                said.maybe(parts.xml_schema_namespace.as_deref())?;
            let xml_schema_location =
                said.maybe(parts.xml_schema_location.as_deref())?;
            let description = said.maybe(parts.description.as_deref())?;
            Ok(tcs_sim_xml_file {
                xml_schema_namespace,
                xml_schema_location,
                description,
                tcspecial: handed(parts.tcspecial),
                tcs_sim: handed(parts.tcs_sim),
                gateway: handed(parts.gateway),
                groups: said.handles(parts.groups),
                devices: said.handles(parts.devices),
                at: parts.at.into(),
            })
        })
    }
}

/// Reads an XML simulator file's text through a C handler.
///
/// # Arguments
///
/// * `text`    - The file's text, NUL-terminated.
/// * `handler` - The callbacks.
/// * `context` - What each callback is given first.
/// * `file`    - Where the file callback's handle is written.
///
/// # Returns
///
/// 0, or -1 with the reason left for `tcs_last_error`.
///
/// # Safety
///
/// As [`tcs_yaml_parse`].
#[no_mangle]
pub unsafe extern "C" fn tcs_sim_xml_parse(
    text: *const c_char,
    handler: *const tcs_sim_xml_handler,
    context: *mut c_void,
    file: *mut *mut c_void,
) -> c_int {
    guard(-1, || {
        let (text, table, file) = arguments(text, handler, file)?;
        let mut calling = Calling {
            table,
            context,
            drop: table.drop,
        };
        // Allocates: the reading of a file, for a station starting.
        if let Some(why) = SimConfigFile::superseded(text, ConfigFormat::Xml) {
            return Err(fail(TcsError::Config(why)));
        }
        let made = sim_xml::parse(text, &mut calling).map_err(fail)?;
        *file = made.handed();
        Ok(0)
    })
}
