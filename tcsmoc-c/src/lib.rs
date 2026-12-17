//! The TCSpecial MOC Correspondent (tcsmoc) for C and C++.
//!
//! What a ground station is built on -- the vehicle's beacons, its data from a
//! gateway node, and commands to it -- behind one header,
//! `include/tcsmoc-c.h`, which says the whole of the interface and is
//! includable from C and C++ alike. Nothing here is a second implementation of
//! anything: each function is the C spelling of a call into `tcsmoc`, so a
//! C or C++ station reads the configuration, counts ports and ages beacons
//! exactly as tcs-moc does.
//!
//! Every function keeps the header's conventions. A handle is a `Box` handed
//! out as a pointer and taken back by its `_close`; a function that cannot do
//! what it was asked returns NULL or -1 and leaves the reason for
//! [`tcs_last_error`]; and no panic crosses into C, where unwinding is
//! undefined -- each body runs under `guard`, and a panic is reported as an
//! error like any other.
//!
//! # Memory
//!
//! What this layer hands to C it holds in buffers of fixed size, so that it
//! allocates nothing as a station runs: the text of an error, what a beacon
//! said, a pass's remarks and warnings -- see `Text` and `Notes`, and
//! `TCS_ERROR_BYTES`, `TCS_TEXT_BYTES` and `TCS_MAX_REMARKS` in the header,
//! which say how large. Text too long for its buffer is cut short at a
//! character, ending "...", so that a cut is seen rather than taken for the
//! whole. Each place that does allocate says so where it does it, and why: the
//! handles, once, at startup, and what tcsmoc itself builds as it reads a
//! beacon, a datum or an answer.
//!
//! The header is written by hand, for people, and `tests/c_and_cpp.rs` is
//! what keeps it honest: it compiles a ground station against it as C with
//! gcc and as C++ with g++, links each with this library, and runs both
//! against a vehicle the test plays.

// The types are named as the header names them, which is how a C reader will
// look for them.
#![allow(non_camel_case_types)]

use std::cell::RefCell;
use std::ffi::{c_char, c_int, CStr, CString};
use std::fmt::{self, Display, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tcsmoc::beacon::{
    Beacons, Contact, Schedule, Stage, Waker, STANDARD_INTERVAL,
};
use tcsmoc::gateway::GatewayReceiver;
use tcsmoc::matched::Matched;
use tcsmoc::ping::{route_of, Pinger, Uplink, NO_MESSAGE};
use tcsmoc::{command_links_of, CommandStatus, TcsClient};
use tcsprotocol::config_digest::{digest_of_graph, ConfigDigest};
use tcsprotocol::consolidation::{Layout, INPUTS_PER_ANSWER};
use tcsprotocol::graph::link_table::LinkTable;
use tcsprotocol::graph::parameters::beacon_interval_of;
use tcsprotocol::graph::units;
use tcsprotocol::graph::{telemetry, Graph};
use tcsprotocol::link_type::{Basic, LinkType};
use tcsprotocol::node::vehicle::compute::{
    from_decision, from_value, node_sends_a_decision, node_sends_a_value,
};
use tcsprotocol::status::ErrorNumber;
use tcsprotocol::unit::Unit;
use tcsprotocol::{
    ArmKey, DHSample, NodeId, ThreadRole, DH_SAMPLE_BYTES, THREADS_PER_ANSWER,
};

/// The size of the buffer `tcs_last_error` returns, its NUL included:
/// `TCS_ERROR_BYTES` in the header.
pub const ERROR_BYTES: usize = 512;

/// The size of each other buffer of text handed to C -- what a beacon said,
/// each remark and warning -- its NUL included: `TCS_TEXT_BYTES`.
pub const TEXT_BYTES: usize = 256;

/// The size of a configuration's digest as text handed to C: sixty-four
/// lower-case hex digits, a SHA-256's, and a NUL: `TCS_DIGEST_TEXT_BYTES`.
pub const DIGEST_TEXT_BYTES: usize =
    2 * tcsprotocol::config_digest::DIGEST_BYTES + 1;

/// How many remarks, and how many warnings, one pass keeps:
/// `TCS_MAX_REMARKS`.
pub const MAX_REMARKS: usize = 8;

/// Reading a configuration through callbacks: the header's `tcs_yaml_parse`
/// and `tcs_xml_parse`.
pub mod reading;

/// Reading a configuration into a tree: the header's `tcs_config_parse`
/// and `tcs_config_free`.
pub mod tree;

// ---- Fixed buffers ----------------------------------------------------------

/// Text held for C in `N` bytes, NUL-terminated, allocating nothing.
///
/// Written with `write!`, a piece at a time, so that a message is put
/// together in place rather than built as a `String` and copied. Text that
/// does not fit is cut at a character, ending "...", and what comes after is
/// dropped. A NUL in what is written, which C would read as the end, is a
/// space.
struct Text<const N: usize> {
    bytes: [u8; N],
    len: usize,
    /// Whether it has been cut short, after which writing does nothing.
    full: bool,
}

impl<const N: usize> Text<N> {
    /// Nothing: an empty string.
    const EMPTY: Self = Self {
        bytes: [0; N],
        len: 0,
        full: false,
    };

    /// Says `text`, in place of what was said before.
    ///
    /// # Arguments
    ///
    /// * `text` - What to hold, cut short at a character, ending "...",
    ///            where it does not fit.
    fn set(&mut self, text: impl Display) {
        self.len = 0;
        self.full = false;
        self.bytes[0] = 0;
        // A cut is the only error, and it has been marked in the text.
        let _ = write!(self, "{text}");
    }

    fn as_ptr(&self) -> *const c_char {
        self.bytes.as_ptr().cast()
    }

    #[cfg(test)]
    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).expect("it holds UTF-8")
    }

    /// End what is held with "...", at a character, where it would not fit.
    fn cut(&mut self) {
        const MARK: &[u8] = b"...";
        let mut end = self.len.min(N - 1 - MARK.len());
        // The held bytes are UTF-8, so a character starts where a byte is
        // not a continuation byte.
        while end > 0 && self.bytes[end] & 0xC0 == 0x80 {
            end -= 1;
        }
        self.bytes[end..end + MARK.len()].copy_from_slice(MARK);
        self.len = end + MARK.len();
        self.bytes[self.len] = 0;
        self.full = true;
    }
}

impl<const N: usize> Write for Text<N> {
    fn write_str(&mut self, said: &str) -> fmt::Result {
        if self.full {
            return Err(fmt::Error);
        }
        for character in said.chars() {
            let character = if character == '\0' { ' ' } else { character };
            let mut encoded = [0u8; 4];
            let encoded = character.encode_utf8(&mut encoded).as_bytes();
            // One byte is kept for the NUL.
            if self.len + encoded.len() > N - 1 {
                self.cut();
                return Err(fmt::Error);
            }
            self.bytes[self.len..self.len + encoded.len()]
                .copy_from_slice(encoded);
            self.len += encoded.len();
        }
        self.bytes[self.len] = 0;
        Ok(())
    }
}

/// Up to [`MAX_REMARKS`] lines of text, for C, allocating nothing.
///
/// A pass rarely says more than one or two things. Where one says more than
/// there is room for, the last line kept says how many were left out, so
/// that a station is not left believing it heard everything.
struct Notes {
    lines: [Text<TEXT_BYTES>; MAX_REMARKS],
    count: usize,
}

impl Notes {
    const EMPTY: Self = Self {
        lines: [Text::EMPTY; MAX_REMARKS],
        count: 0,
    };

    /// Holds `said`, in place of what was held before.
    ///
    /// # Arguments
    ///
    /// * `said` - The lines to hold. Where there are more than
    ///            [`MAX_REMARKS`], the first `MAX_REMARKS - 1` are kept and
    ///            the last line says how many more there were.
    fn set(&mut self, said: &[String]) {
        if said.len() <= MAX_REMARKS {
            for (line, text) in self.lines.iter_mut().zip(said) {
                line.set(text);
            }
            self.count = said.len();
        } else {
            let kept = MAX_REMARKS - 1;
            for (line, text) in self.lines.iter_mut().zip(&said[..kept]) {
                line.set(text);
            }
            self.lines[kept]
                .set(format_args!("... and {} more", said.len() - kept));
            self.count = MAX_REMARKS;
        }
    }

    fn get(&self, index: usize) -> Option<&Text<TEXT_BYTES>> {
        self.lines[..self.count].get(index)
    }
}

// ---- Errors -----------------------------------------------------------------

thread_local! {
    /// What went wrong with this thread's last call that failed.
    static LAST_ERROR: RefCell<Text<ERROR_BYTES>> =
        const { RefCell::new(Text::EMPTY) };
}

/// That a call failed, its reason already left for [`tcs_last_error`].
struct Failed;

/// Leave `why` for [`tcs_last_error`], written straight into its buffer.
fn fail(why: impl Display) -> Failed {
    LAST_ERROR.with(|last| last.borrow_mut().set(why));
    Failed
}

/// Runs `body`, turning a panic into a failure and a failure into
/// `otherwise`.
///
/// # Arguments
///
/// * `otherwise` - What to return where `body` fails or panics.
/// * `body`      - The work, which leaves the reason for
///                 [`tcs_last_error`] where it fails.
///
/// # Returns
///
/// What `body` returned, or `otherwise`.
fn guard<T>(otherwise: T, body: impl FnOnce() -> Result<T, Failed>) -> T {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok(value)) => value,
        Ok(Err(Failed)) => otherwise,
        Err(_) => {
            fail(
                "an internal error in tcsmoc: this is a bug, and worth \
                 reporting",
            );
            otherwise
        }
    }
}

/// Reads a string from C.
///
/// # Arguments
///
/// * `text` - The string.
/// * `what` - What the string is, as an error names it: "the path".
///
/// # Returns
///
/// The string, borrowed from C.
///
/// # Errors
///
/// `Failed`, its reason left for [`tcs_last_error`], where `text` is NULL or
/// not UTF-8.
///
/// # Safety
///
/// `text` is NULL or points to a NUL-terminated string.
unsafe fn text_of<'a>(
    text: *const c_char,
    what: &str,
) -> Result<&'a str, Failed> {
    if text.is_null() {
        return Err(fail(format_args!("{what} is NULL")));
    }
    CStr::from_ptr(text)
        .to_str()
        .map_err(|_| fail(format_args!("{what} is not UTF-8")))
}

/// The handle behind a pointer from C, or why not.
///
/// # Safety
///
/// `handle` is NULL or was made by this library and not yet closed.
unsafe fn handle_of<'a, T>(
    handle: *const T,
    what: &str,
) -> Result<&'a T, Failed> {
    handle
        .as_ref()
        .ok_or_else(|| fail(format_args!("{what} is NULL")))
}

/// The same, to change.
///
/// # Safety
///
/// As [`handle_of`], and used from one thread at a time.
unsafe fn handle_of_mut<'a, T>(
    handle: *mut T,
    what: &str,
) -> Result<&'a mut T, Failed> {
    handle
        .as_mut()
        .ok_or_else(|| fail(format_args!("{what} is NULL")))
}

/// Somewhere to put an answer, or why not.
///
/// # Safety
///
/// `out` is NULL or points to a `T` that may be written.
unsafe fn out_of<'a, T>(out: *mut T, what: &str) -> Result<&'a mut T, Failed> {
    out.as_mut()
        .ok_or_else(|| fail(format_args!("{what} is NULL")))
}

// ---- The library ------------------------------------------------------------

/// This library's version: `"0.1.0"`.
#[no_mangle]
pub extern "C" fn tcs_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

/// What went wrong with this thread's last call that failed, or `""`.
#[no_mangle]
pub extern "C" fn tcs_last_error() -> *const c_char {
    // The buffer is the thread's for as long as the thread is, so the pointer
    // outlives the borrow.
    LAST_ERROR.with(|last| last.borrow().as_ptr())
}

// ---- A configuration --------------------------------------------------------

/// A configuration, read and checked as the vehicle reads it.
pub struct tcs_configuration {
    path: PathBuf,
    graph: Graph,
    digest: ConfigDigest,
    /// Sixty-four hex digits and a NUL.
    digest_text: Text<DIGEST_TEXT_BYTES>,
    /// Whether the station using this configuration is matched with the
    /// vehicle, and what it has received: kept by every beacon watch made
    /// from this configuration, and read by every client and gateway node made
    /// from it, which each hold a clone. The station is the configuration's
    /// holder, so this is where its match is.
    matched: Matched,
}

/// Reads and checks the configuration at `path`, as the vehicle does.
///
/// # Arguments
///
/// * `path` - The configuration file, YAML or XML by its extension.
///
/// # Returns
///
/// The configuration, or NULL where it cannot be read, its digest cannot be
/// taken, or the vehicle would refuse it.
///
/// # Safety
///
/// `path` is NULL or a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_open(
    path: *const c_char,
) -> *mut tcs_configuration {
    guard(std::ptr::null_mut(), || {
        // Allocates, once, at startup: the path, the graph a whole
        // configuration is read into, and the handle, which outlives this
        // call and whose size C does not see. Nothing of this is done again
        // as a station runs.
        let path = PathBuf::from(text_of(path, "the path")?);
        let graph = Graph::load(&path)
            .map_err(|e| fail(format_args!("{}: {e}", path.display())))?;
        // The checks the vehicle runs before it opens anything: a station
        // should not run on a configuration the vehicle would refuse.
        let problems = graph.check();
        if let Some(problem) = problems.first() {
            return Err(fail(format_args!(
                "{}: {}",
                path.display(),
                problem.describe()
            )));
        }
        let digest = digest_of_graph(&graph)
            .map_err(|e| fail(format_args!("{}: {e}", path.display())))?;
        let mut digest_text = Text::EMPTY;
        digest_text.set(digest);
        Ok(Box::into_raw(Box::new(tcs_configuration {
            path,
            graph,
            digest,
            digest_text,
            matched: Matched::for_configuration(digest),
        })))
    })
}

/// Free a configuration.
///
/// # Safety
///
/// `configuration` is NULL or was made by `tcs_configuration_open` and not
/// yet closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_close(
    configuration: *mut tcs_configuration,
) {
    if !configuration.is_null() {
        drop(Box::from_raw(configuration));
    }
}

/// Gives the configuration's digest, as sixty-four hex digits.
///
/// # Arguments
///
/// * `configuration` - The configuration.
///
/// # Returns
///
/// The digest, held by the configuration, or NULL where `configuration` is
/// NULL.
///
/// # Safety
///
/// As [`tcs_configuration_close`], not yet closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_digest(
    configuration: *const tcs_configuration,
) -> *const c_char {
    guard(std::ptr::null(), || {
        Ok(handle_of(configuration, "the configuration")?
            .digest_text
            .as_ptr())
    })
}

/// Writes what the vehicle and the ground work out of the configuration at
/// `path` -- its link table, as YAML, after its link digest: what
/// `tcs-verify --links` prints (`tcsprotocol::graph::link_table`) -- into
/// `out`, as `snprintf` does: as much as fits, NUL-terminated, and the
/// length of the whole.
///
/// # Arguments
///
/// * `path` - The configuration file, YAML or XML by its extension.
/// * `out`  - Where the text is written, or NULL to ask only its length.
/// * `size` - How many bytes `out` holds, its NUL included.
///
/// # Returns
///
/// The text's length, without its NUL, which is all of it where it is less
/// than `size`; or -1 where the file does not read or its links do not work
/// out.
///
/// # Safety
///
/// `path` NULL or a NUL-terminated string; `out` NULL or writable for
/// `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn tcs_links_of_file(
    path: *const c_char,
    out: *mut c_char,
    size: usize,
) -> i64 {
    guard(-1, || {
        let path = PathBuf::from(text_of(path, "the path")?);
        // Allocates: the graph and the text, once, for a station starting.
        let graph = Graph::load(&path)
            .map_err(|e| fail(format_args!("{}: {e}", path.display())))?;
        let table = LinkTable::of(&graph).map_err(|refused| {
            fail(format_args!("{}: {}", path.display(), refused.why))
        })?;
        let text = table.yaml(&path.display().to_string());
        Ok(written(text.as_bytes(), out, size))
    })
}

/// Writes the digest of the configuration at `path` -- what the vehicle
/// flying it announces in every beacon, as `tcs-verify --digest` gives it
/// -- into `out`, as sixty-four hex digits and a NUL.
///
/// # Arguments
///
/// * `path` - The configuration file, YAML or XML by its extension.
/// * `out`  - Where the digest is written: [`DIGEST_TEXT_BYTES`] bytes.
///
/// # Returns
///
/// 0, or -1 where the file does not read.
///
/// # Safety
///
/// `path` NULL or a NUL-terminated string; `out` NULL or writable for
/// [`DIGEST_TEXT_BYTES`] bytes.
#[no_mangle]
pub unsafe extern "C" fn tcs_digest_of_file(
    path: *const c_char,
    out: *mut c_char,
) -> c_int {
    guard(-1, || {
        let path = PathBuf::from(text_of(path, "the path")?);
        let digest = tcsprotocol::config_digest::digest_of_file(&path)
            .map_err(|e| fail(format_args!("{}: {e}", path.display())))?;
        if out.is_null() {
            return Err(fail("where the digest is written is NULL"));
        }
        written(digest.to_string().as_bytes(), out, DIGEST_TEXT_BYTES);
        Ok(0)
    })
}

/// Copies text into a C buffer as `snprintf` does.
///
/// # Arguments
///
/// * `text` - The text, with no NUL in it.
/// * `out`  - The buffer, or NULL to write nothing.
/// * `size` - How many bytes it holds.
///
/// # Returns
///
/// The text's length.
///
/// # Safety
///
/// `out` NULL or writable for `size` bytes.
unsafe fn written(text: &[u8], out: *mut c_char, size: usize) -> i64 {
    if !out.is_null() && size > 0 {
        let fits = text.len().min(size - 1);
        std::ptr::copy_nonoverlapping(text.as_ptr(), out.cast::<u8>(), fits);
        *out.add(fits) = 0;
    }
    i64::try_from(text.len()).unwrap_or(i64::MAX)
}

/// Finds the id of the node called `name`.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `name`          - The node's name.
/// * `id`            - Where the id is written.
///
/// # Returns
///
/// 0, or -1 where there is no such node, its id does not fit in 32 bits, or
/// an argument is NULL.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`]; `name` NULL or a
/// NUL-terminated string; `id` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_node_id(
    configuration: *const tcs_configuration,
    name: *const c_char,
    id: *mut u32,
) -> c_int {
    guard(-1, || {
        let configuration = handle_of(configuration, "the configuration")?;
        let name = text_of(name, "the node's name")?;
        let out = out_of(id, "the id")?;
        // Allocates: tcsmoc's map of every node's id. A station asks for an
        // id as it starts, to know which node to command, and not as it runs.
        let ids = telemetry::ids(&configuration.graph);
        let found = ids.get(name).ok_or_else(|| {
            fail(format_args!(
                "{}: there is no node called \"{name}\"",
                configuration.path.display()
            ))
        })?;
        *out = u32::try_from(*found)
            .map_err(|_| fail(format_args!("\"{name}\"'s id is too large")))?;
        Ok(0)
    })
}

/// What the header's `tcs_counts` is: the same fields in the same order.
#[repr(C)]
pub struct tcs_counts {
    received: u64,
    processed: u64,
    malformed: u64,
    mismatched: u64,
}

/// Says whether the station using this configuration is matched with the
/// vehicle, for listening and for commanding.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `listening`     - Where 1 is written when the last beacon heard, since
///                     the configuration was opened, is recent, has its
///                     restart flag clear and carries this configuration's
///                     checksum; 0 when not.
/// * `commanding`    - Where 1 is written when it is matched for listening
///                     and a Connect of its own has been answered with its
///                     checksum since the match last ended; 0 when not.
///
/// # Returns
///
/// 0, or -1 where an argument is NULL.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`]; `listening` and
/// `commanding` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_matched(
    configuration: *const tcs_configuration,
    listening: *mut c_int,
    commanding: *mut c_int,
) -> c_int {
    guard(-1, || {
        let configuration = handle_of(configuration, "the configuration")?;
        let listening = out_of(listening, "listening")?;
        let commanding = out_of(commanding, "commanding")?;
        *listening = c_int::from(configuration.matched.for_listening());
        *commanding = c_int::from(configuration.matched.for_commanding());
        Ok(0)
    })
}

/// Says what the station using this configuration has received from the
/// vehicle, data and answers: every packet in exactly one of processed,
/// malformed and dropped for a configuration mismatch.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `counts`        - Where the counts are written.
///
/// # Returns
///
/// 0, or -1 where an argument is NULL.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`]; `counts` NULL or
/// writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_counts(
    configuration: *const tcs_configuration,
    counts: *mut tcs_counts,
) -> c_int {
    guard(-1, || {
        let configuration = handle_of(configuration, "the configuration")?;
        let out = out_of(counts, "the counts")?;
        let counted = configuration.matched.counts();
        *out = tcs_counts {
            received: counted.received(),
            processed: counted.processed,
            malformed: counted.malformed,
            mismatched: counted.mismatched,
        };
        Ok(0)
    })
}

// ---- Beacons ----------------------------------------------------------------

/// Numbers a stage as the header's `tcs_stage` does.
///
/// # Arguments
///
/// * `stage` - The stage.
///
/// # Returns
///
/// Its number, 0 to 3.
fn stage_number(stage: Stage) -> c_int {
    match stage {
        Stage::Unheard => 0,
        Stage::Heard => 1,
        Stage::Aging => 2,
        Stage::Waiting => 3,
    }
}

/// What the header's `tcs_pass` is: the same fields in the same order.
#[repr(C)]
pub struct tcs_pass {
    stage: c_int,
    lit: c_int,
    in_contact: c_int,
    heard: c_int,
    at_seconds: i64,
    at_nanos: u32,
    restarted: c_int,
    restart_flag: c_int,
    memory_locked: c_int,
    ask_status: c_int,
}

/// Names a stage as a person reads it.
///
/// # Arguments
///
/// * `stage` - The stage's number, as `tcs_stage` numbers it.
///
/// # Returns
///
/// "Unheard", "Heard", "Aging" or "Waiting", or "" for a number that is no
/// stage; static.
#[no_mangle]
pub extern "C" fn tcs_stage_label(stage: c_int) -> *const c_char {
    let label: &'static CStr = match stage {
        0 => c"Unheard",
        1 => c"Heard",
        2 => c"Aging",
        3 => c"Waiting",
        _ => c"",
    };
    // The words are Stage::label's: see the test that holds them to it.
    label.as_ptr()
}

/// The ground's end of the beacon link, and what the last pass said.
pub struct tcs_beacons {
    beacons: Beacons,
    said: Text<TEXT_BYTES>,
    remarks: Notes,
    warnings: Notes,
    /// The configuration's match, which every pass is handed to.
    matched: Matched,
}

/// Listens where the configuration says beacons arrive: at a socket, or,
/// for a configuration that answers to cFS, from this process's peer of
/// its software bus.
///
/// # Arguments
///
/// * `configuration` - The configuration, which must have a tcspecial
///                     section.
///
/// # Returns
///
/// The beacon watch, or NULL where the configuration states no beacon link
/// or beacons cannot be received.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`].
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_listen(
    configuration: *const tcs_configuration,
) -> *mut tcs_beacons {
    guard(std::ptr::null_mut(), || {
        let configuration = handle_of(configuration, "the configuration")?;
        let graph = &configuration.graph;
        let place = configuration.path.display();
        let interval = beacon_interval_of(graph)
            .map_err(|e| fail(format_args!("{place}: {e}")))?
            .unwrap_or(STANDARD_INTERVAL);
        // At the socket the beacon link states, or from this process's
        // peer of a software bus.
        let beacons = tcsmoc::beacon::open(
            graph,
            Schedule::for_interval(interval),
            Some(configuration.digest),
        )
        .map_err(|e| fail(format_args!("{place}: {e}")))?
        .ok_or_else(|| {
            fail(format_args!(
                "{place} has no tcspecial section, so sends no beacons"
            ))
        })?;
        let mut said = Text::EMPTY;
        said.set(tcsmoc::beacon::NO_BEACON_MESSAGE);
        // Allocates, once, at startup: the handle, which outlives this call
        // and whose size C does not see -- the fixed buffers in it included.
        Ok(Box::into_raw(Box::new(tcs_beacons {
            beacons,
            said,
            remarks: Notes::EMPTY,
            warnings: Notes::EMPTY,
            matched: configuration.matched.clone(),
        })))
    })
}

/// Runs one pass of the beacon watch, waiting for a beacon or for the stage
/// to change by itself, and keeps what it said for the calls that ask.
///
/// # Arguments
///
/// * `beacons` - The beacon watch.
/// * `pass`    - Where what the pass found is written.
///
/// # Returns
///
/// 0, or -1 where either argument is NULL.
///
/// # Safety
///
/// `beacons` NULL or made by `tcs_beacons_listen` and not yet closed, used
/// from one thread at a time; `pass` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_pass(
    beacons: *mut tcs_beacons,
    pass: *mut tcs_pass,
) -> c_int {
    guard(-1, || {
        let watch = handle_of_mut(beacons, "the beacons")?;
        let out = out_of(pass, "the pass")?;
        // Allocates nothing but what tcsmoc does: a remark or warning, on
        // the pass where something changed. What the pass holds is copied
        // into the handle's fixed buffers.
        let found = watch.beacons.pass();
        // Every pass to the station's match, which a beacon begins and ends
        // and a beacon going overdue ends.
        watch.matched.heard(found);
        let at = found
            .at
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .unwrap_or(Duration::ZERO);
        *out = tcs_pass {
            stage: stage_number(found.showing.stage),
            lit: c_int::from(found.showing.lit),
            in_contact: c_int::from(found.contact == Contact::Made),
            heard: c_int::from(found.at.is_some()),
            at_seconds: i64::try_from(at.as_secs()).unwrap_or(i64::MAX),
            at_nanos: at.subsec_nanos(),
            restarted: c_int::from(found.restarted),
            restart_flag: c_int::from(found.restart_flag),
            memory_locked: c_int::from(found.memory_locked),
            ask_status: c_int::from(found.ask_status),
        };
        watch.said.set(&found.said);
        watch.remarks.set(&found.remarks);
        watch.warnings.set(&found.warnings);
        Ok(0)
    })
}

/// What the last beacon said.
///
/// # Safety
///
/// `beacons` as [`tcs_beacons_pass`].
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_said(
    beacons: *const tcs_beacons,
) -> *const c_char {
    guard(std::ptr::null(), || {
        Ok(handle_of(beacons, "the beacons")?.said.as_ptr())
    })
}

/// How many remarks the last pass made.
///
/// # Safety
///
/// `beacons` as [`tcs_beacons_pass`].
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_remark_count(
    beacons: *const tcs_beacons,
) -> usize {
    guard(0, || Ok(handle_of(beacons, "the beacons")?.remarks.count))
}

/// Gives one of the last pass's remarks.
///
/// # Arguments
///
/// * `beacons` - The beacon watch.
/// * `index`   - Which remark, counted from 0.
///
/// # Returns
///
/// The remark, held by the watch, or NULL past the end.
///
/// # Safety
///
/// `beacons` as [`tcs_beacons_pass`].
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_remark(
    beacons: *const tcs_beacons,
    index: usize,
) -> *const c_char {
    guard(std::ptr::null(), || {
        let watch = handle_of(beacons, "the beacons")?;
        let said = watch.remarks.get(index).ok_or_else(|| {
            fail(format_args!(
                "there are {} remarks, and no remark {index}",
                watch.remarks.count
            ))
        })?;
        Ok(said.as_ptr())
    })
}

/// How many warnings the last pass made.
///
/// # Safety
///
/// `beacons` as [`tcs_beacons_pass`].
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_warning_count(
    beacons: *const tcs_beacons,
) -> usize {
    guard(0, || Ok(handle_of(beacons, "the beacons")?.warnings.count))
}

/// Gives one of the last pass's warnings.
///
/// # Arguments
///
/// * `beacons` - The beacon watch.
/// * `index`   - Which warning, counted from 0.
///
/// # Returns
///
/// The warning, held by the watch, or NULL past the end.
///
/// # Safety
///
/// `beacons` as [`tcs_beacons_pass`].
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_warning(
    beacons: *const tcs_beacons,
    index: usize,
) -> *const c_char {
    guard(std::ptr::null(), || {
        let watch = handle_of(beacons, "the beacons")?;
        let said = watch.warnings.get(index).ok_or_else(|| {
            fail(format_args!(
                "there are {} warnings, and no warning {index}",
                watch.warnings.count
            ))
        })?;
        Ok(said.as_ptr())
    })
}

/// Stop listening.
///
/// # Safety
///
/// `beacons` NULL or made by `tcs_beacons_listen` and not yet closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_close(beacons: *mut tcs_beacons) {
    if !beacons.is_null() {
        drop(Box::from_raw(beacons));
    }
}

/// What ends a beacon watch's pass from another thread.
///
/// A handle of its own, not a call on the watch's, because the thread waking
/// a watch is not the one in its pass, and a watch is used from one thread
/// at a time.
pub struct tcs_beacons_waker {
    waker: Waker,
}

/// Makes what wakes a beacon watch's pass from another thread.
///
/// # Arguments
///
/// * `beacons` - The beacon watch.
///
/// # Returns
///
/// The waker, or NULL where `beacons` is NULL or its socket cannot be
/// copied.
///
/// # Safety
///
/// `beacons` as [`tcs_beacons_pass`], and not in a pass on another thread.
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_waker_open(
    beacons: *const tcs_beacons,
) -> *mut tcs_beacons_waker {
    guard(std::ptr::null_mut(), || {
        let watch = handle_of(beacons, "the beacons")?;
        let waker = watch.beacons.waker().map_err(|e| {
            fail(format_args!("the beacon watch cannot be woken: {e}"))
        })?;
        // Allocates, once, before the watch's thread is started.
        Ok(Box::into_raw(Box::new(tcs_beacons_waker { waker })))
    })
}

/// Ends the pass the watch is in, or its next one: the pass finds nothing.
///
/// # Arguments
///
/// * `waker` - The waker of the watch.
///
/// # Returns
///
/// 0, or -1 where `waker` is NULL or the wakeup could not be sent.
///
/// # Safety
///
/// `waker` NULL or made by `tcs_beacons_waker_open` and not yet closed. Any
/// thread may call it, at any time, while the watch is open.
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_wake(
    waker: *const tcs_beacons_waker,
) -> c_int {
    guard(-1, || {
        let waker = handle_of(waker, "the waker")?;
        waker.waker.wake().map_err(|e| {
            fail(format_args!("the beacon watch was not woken: {e}"))
        })?;
        Ok(0)
    })
}

/// Frees a waker.
///
/// # Arguments
///
/// * `waker` - The waker, or NULL to do nothing.
///
/// # Safety
///
/// `waker` NULL or made by `tcs_beacons_waker_open` and not yet closed, and
/// not in a `tcs_beacons_wake` on another thread.
#[no_mangle]
pub unsafe extern "C" fn tcs_beacons_waker_close(
    waker: *mut tcs_beacons_waker,
) {
    if !waker.is_null() {
        drop(Box::from_raw(waker));
    }
}

// ---- The vehicle's data -----------------------------------------------------

/// A gateway node, open, and the last datum it received.
pub struct tcs_gateway {
    gateway: GatewayReceiver,
    /// Each source's name as C reads it, in the order tcsmoc numbers them,
    /// made once when the node is opened: a datum's source is one of these,
    /// so a receive points at one rather than copying a name.
    names: Vec<CString>,
    /// Where each datum is received, made once when the node is opened and
    /// room for any: it holds the last until the next receive.
    data: Vec<u8>,
}

/// What the header's `tcs_datum` is.
#[repr(C)]
pub struct tcs_datum {
    source: *const c_char,
    data: *const u8,
    length: usize,
}

/// Opens the gateway node called `gateway`.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `gateway`       - The gateway node's name.
///
/// # Returns
///
/// The gateway node, or NULL where it cannot be opened.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`]; `gateway` NULL or a
/// NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn tcs_gateway_open(
    configuration: *const tcs_configuration,
    gateway: *const c_char,
) -> *mut tcs_gateway {
    guard(std::ptr::null_mut(), || {
        let configuration = handle_of(configuration, "the configuration")?;
        let name = text_of(gateway, "the gateway node's name")?;
        let mut gateway = GatewayReceiver::open(&configuration.graph, name)
            .map_err(|e| {
                fail(format_args!("{}: {e}", configuration.path.display()))
            })?;
        // Read only while the station is matched with the vehicle, which
        // its beacon watch keeps, and counted with what else it receives.
        gateway.gated_by(configuration.matched.clone());
        // Allocates, once, at startup: the handle, which outlives this call;
        // the names of the node's sources, which are known now and read by
        // every receive after; and the buffer every datum is received in.
        let names = gateway
            .sources()
            .iter()
            .map(|source| {
                CString::new(source.replace('\0', " ")).unwrap_or_default()
            })
            .collect();
        let data = vec![0; gateway.datum_bytes()];
        Ok(Box::into_raw(Box::new(tcs_gateway {
            gateway,
            names,
            data,
        })))
    })
}

/// Takes the next datum from any of the node's sources.
///
/// # Arguments
///
/// * `gateway` - The gateway node.
/// * `wait_ms` - How long to wait, in milliseconds, or for ever where it is
///               negative.
/// * `datum`   - Where the datum is written; its source and bytes are the
///               node's, good until the next receive.
///
/// # Returns
///
/// 1 for a datum, 0 for none in that time, -1 on an error.
///
/// # Safety
///
/// `gateway` NULL or made by `tcs_gateway_open` and not yet closed, used from
/// one thread at a time; `datum` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_gateway_receive(
    gateway: *mut tcs_gateway,
    wait_ms: i64,
    datum: *mut tcs_datum,
) -> c_int {
    guard(-1, || {
        let node = handle_of_mut(gateway, "the gateway node")?;
        let out = out_of(datum, "the datum")?;
        let wait = u64::try_from(wait_ms).ok().map(Duration::from_millis);
        let Some(arrival) = node
            .gateway
            .receive_into(wait, &mut node.data)
            .map_err(fail)?
        else {
            return Ok(0);
        };
        let Some(source) = node.names.get(arrival.source) else {
            return Err(fail(format_args!(
                "a datum came from source {}, which this gateway node does not \
                 draw",
                arrival.source
            )));
        };
        *out = tcs_datum {
            source: source.as_ptr(),
            data: node.data.as_ptr(),
            length: arrival.length,
        };
        Ok(1)
    })
}

/// Close a gateway node.
///
/// # Safety
///
/// `gateway` NULL or made by `tcs_gateway_open` and not yet closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_gateway_close(gateway: *mut tcs_gateway) {
    if !gateway.is_null() {
        drop(Box::from_raw(gateway));
    }
}

/// Says whether what a node sends is a value: four bytes of a signed count of
/// micro-kelvin, which [`tcs_value_kelvin`] reads. The configuration's answer,
/// `tcsprotocol::node::vehicle::compute::node_sends_a_value`, and never a
/// guess from a datum's width, every four bytes reading as a value.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `node`          - The node's name.
/// * `values`        - Where 1 is written when it sends values, 0 when not.
///
/// # Returns
///
/// 0, or -1 where there is no such node or an argument is NULL.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`]; `node` NULL or a
/// NUL-terminated string; `values` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_sends_values(
    configuration: *const tcs_configuration,
    node: *const c_char,
    values: *mut c_int,
) -> c_int {
    guard(-1, || {
        let configuration = handle_of(configuration, "the configuration")?;
        let name = text_of(node, "the node's name")?;
        let out = out_of(values, "values")?;
        let node = configuration.graph.node(name).ok_or_else(|| {
            fail(format_args!(
                "{}: there is no node called \"{name}\"",
                configuration.path.display()
            ))
        })?;
        *out =
            c_int::from(node_sends_a_value(&node.node_type, &node.attributes));
        Ok(0)
    })
}

/// Reads a value -- four bytes of a signed count of micro-kelvin, most
/// significant first -- as a temperature in kelvin, by
/// `tcsprotocol::node::vehicle::compute::from_value`, the one statement of
/// what a value is.
///
/// # Arguments
///
/// * `data`   - The datum's bytes.
/// * `length` - How many bytes `data` holds.
/// * `kelvin` - Where the temperature is written.
///
/// # Returns
///
/// 0, or -1 where the datum is not four bytes long or an argument is NULL.
///
/// # Safety
///
/// `data` NULL with `length` 0, or `length` readable bytes; `kelvin` NULL or
/// writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_value_kelvin(
    data: *const u8,
    length: usize,
    kelvin: *mut f64,
) -> c_int {
    guard(-1, || {
        let out = out_of(kelvin, "kelvin")?;
        let data = bytes_of(data, length)?;
        // Allocates, in tcsprotocol, only where what arrived is not a
        // value, to say why. Copied here into a fixed buffer.
        *out = from_value(data, Unit::Kelvin, "the datum").map_err(fail)?;
        Ok(0)
    })
}

/// A unit's symbol as C takes it: terminated, and for ever.
///
/// # Arguments
///
/// * `unit` - The unit.
///
/// # Returns
///
/// Its symbol, as `tcsprotocol::unit::Unit::symbol` spells it.
fn c_symbol(unit: Unit) -> &'static CStr {
    match unit {
        Unit::Kelvin => c"K",
        Unit::Volt => c"V",
        Unit::Ampere => c"A",
        Unit::Watt => c"W",
        Unit::Metre => c"m",
        Unit::MetrePerSecond => c"m/s",
        Unit::MetrePerSecondSquared => c"m/s2",
        Unit::Newton => c"N",
        Unit::KilogramPerSecond => c"kg/s",
        Unit::Ratio => c"ratio",
    }
}

/// Says what unit a node's values are in, as the configuration says:
/// `tcsprotocol::graph::units::unit_of`, and never the datum's width.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `node`          - The node's name.
/// * `symbol`        - Where the unit's symbol is written -- `K`, `V`,
///                     `m/s` -- good for as long as the program runs, or
///                     NULL where the node does not send values.
///
/// # Returns
///
/// 0, or -1 where there is no such node or an argument is NULL.
///
/// # Safety
///
/// As [`tcs_configuration_sends_values`]; `symbol` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_value_unit(
    configuration: *const tcs_configuration,
    node: *const c_char,
    symbol: *mut *const c_char,
) -> c_int {
    guard(-1, || {
        let configuration = handle_of(configuration, "the configuration")?;
        let name = text_of(node, "the node's name")?;
        let out = out_of(symbol, "symbol")?;
        if configuration.graph.node(name).is_none() {
            return Err(fail(format_args!(
                "{}: there is no node called \"{name}\"",
                configuration.path.display()
            )));
        }
        *out = units::unit_of(&configuration.graph, name)
            .map_or(std::ptr::null(), |unit| c_symbol(unit).as_ptr());
        Ok(0)
    })
}

/// Reads a value -- four bytes of a signed count of its unit's steps, most
/// significant first -- as a number in that unit, by
/// `tcsprotocol::node::vehicle::compute::from_value`, the one statement of
/// what a value is.
///
/// # Arguments
///
/// * `symbol` - The unit, as [`tcs_configuration_value_unit`] gives it.
/// * `data`   - The datum's bytes.
/// * `length` - How many bytes `data` holds.
/// * `value`  - Where the number is written.
///
/// # Returns
///
/// 0, or -1 where the unit is not one, the datum is not four bytes long,
/// or an argument is NULL.
///
/// # Safety
///
/// `symbol` NULL or a NUL-terminated string; `data` NULL with `length` 0,
/// or `length` readable bytes; `value` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_value_in(
    symbol: *const c_char,
    data: *const u8,
    length: usize,
    value: *mut f64,
) -> c_int {
    guard(-1, || {
        let unit = Unit::of(text_of(symbol, "the unit")?).map_err(fail)?;
        let out = out_of(value, "value")?;
        let data = bytes_of(data, length)?;
        *out = from_value(data, unit, "the datum").map_err(fail)?;
        Ok(0)
    })
}

/// Says whether what a node sends is a decision: a `boolean`, the one byte
/// 1 or 0, which [`tcs_decision_on`] reads. The configuration's answer,
/// `tcsprotocol::node::vehicle::compute::node_sends_a_decision`.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `node`          - The node's name.
/// * `decisions`     - Where 1 is written when it sends decisions, 0 when
///                     not.
///
/// # Returns
///
/// 0, or -1 where there is no such node or an argument is NULL.
///
/// # Safety
///
/// As [`tcs_configuration_sends_values`].
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_sends_decisions(
    configuration: *const tcs_configuration,
    node: *const c_char,
    decisions: *mut c_int,
) -> c_int {
    guard(-1, || {
        let configuration = handle_of(configuration, "the configuration")?;
        let name = text_of(node, "the node's name")?;
        let out = out_of(decisions, "decisions")?;
        let node = configuration.graph.node(name).ok_or_else(|| {
            fail(format_args!(
                "{}: there is no node called \"{name}\"",
                configuration.path.display()
            ))
        })?;
        *out = c_int::from(node_sends_a_decision(
            &node.node_type,
            &node.attributes,
        ));
        Ok(0)
    })
}

/// Reads a decision -- a `boolean`, the one byte 1 or 0 -- as on or off, by
/// `tcsprotocol::node::vehicle::compute::from_decision`, the one statement
/// of what a decision is.
///
/// # Arguments
///
/// * `data`   - The datum's bytes.
/// * `length` - How many bytes `data` holds.
/// * `on`     - Where 1 is written for on, 0 for off.
///
/// # Returns
///
/// 0, or -1 where the datum is not a decision or an argument is NULL.
///
/// # Safety
///
/// `data` NULL with `length` 0, or `length` readable bytes; `on` NULL or
/// writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_decision_on(
    data: *const u8,
    length: usize,
    on: *mut c_int,
) -> c_int {
    guard(-1, || {
        let out = out_of(on, "on")?;
        let data = bytes_of(data, length)?;
        // Allocates, in tcsprotocol, only where what arrived is not a
        // decision, to say why. Copied here into a fixed buffer.
        *out = c_int::from(from_decision(data, "the datum").map_err(fail)?);
        Ok(0)
    })
}

/// Reads an unsigned whole number of `width` bytes, most significant first:
/// a `u8` to `u64` a node states it sends -- a sensor's reading, what a set
/// of GPIO lines is.
///
/// # Arguments
///
/// * `data`   - The datum's bytes.
/// * `length` - How many bytes `data` holds.
/// * `width`  - How many bytes the number is: 1, 2, 4 or 8.
/// * `value`  - Where the number is written.
///
/// # Returns
///
/// 0, or -1 where the datum is not `width` bytes, `width` is none of those,
/// or an argument is NULL.
///
/// # Safety
///
/// As [`tcs_decision_on`].
#[no_mangle]
pub unsafe extern "C" fn tcs_unsigned_in(
    data: *const u8,
    length: usize,
    width: usize,
    value: *mut u64,
) -> c_int {
    guard(-1, || {
        let out = out_of(value, "value")?;
        let data = bytes_of(data, length)?;
        *out = whole_of(data, width)?;
        Ok(0)
    })
}

/// Reads a signed whole number of `width` bytes, most significant first, in
/// two's complement: an `i8` to `i64` a node states it sends.
///
/// # Arguments
///
/// * `data`   - The datum's bytes.
/// * `length` - How many bytes `data` holds.
/// * `width`  - How many bytes the number is: 1, 2, 4 or 8.
/// * `value`  - Where the number is written.
///
/// # Returns
///
/// 0, or -1 where the datum is not `width` bytes, `width` is none of those,
/// or an argument is NULL.
///
/// # Safety
///
/// As [`tcs_decision_on`].
#[no_mangle]
pub unsafe extern "C" fn tcs_signed_in(
    data: *const u8,
    length: usize,
    width: usize,
    value: *mut i64,
) -> c_int {
    guard(-1, || {
        let out = out_of(value, "value")?;
        let data = bytes_of(data, length)?;
        let raw = whole_of(data, width)?;
        // Shifted to the top and back, which carries the sign down.
        let shift = 64 - 8 * width as u32;
        *out = ((raw << shift) as i64) >> shift;
        Ok(0)
    })
}

/// Reads a float of `width` bytes, IEEE 754, most significant byte first:
/// an `f32` or an `f64` a node states it sends -- a slider's setting, say.
///
/// # Arguments
///
/// * `data`   - The datum's bytes.
/// * `length` - How many bytes `data` holds.
/// * `width`  - How many bytes the float is: 4 for an `f32`, 8 for an `f64`.
/// * `value`  - Where the float is written, an `f32` widened, which is
///              exact.
///
/// # Returns
///
/// 0, or -1 where the datum is not `width` bytes, `width` is neither of
/// those, or an argument is NULL.
///
/// # Safety
///
/// As [`tcs_decision_on`].
#[no_mangle]
pub unsafe extern "C" fn tcs_float_in(
    data: *const u8,
    length: usize,
    width: usize,
    value: *mut f64,
) -> c_int {
    guard(-1, || {
        let out = out_of(value, "value")?;
        let data = bytes_of(data, length)?;
        if ![4, 8].contains(&width) {
            return Err(fail(format_args!(
                "a float is 4 or 8 bytes, an f32 or an f64, and {width} was \
                 asked for"
            )));
        }
        // Its bits, read as a whole number is, then taken as a float's.
        let bits = whole_of(data, width)?;
        *out = if width == 4 {
            f64::from(f32::from_bits(bits as u32))
        } else {
            f64::from_bits(bits)
        };
        Ok(0)
    })
}

/// Reads text: a `string` a node states it sends, UTF-8 and at most the
/// bytes its type's most says, as `LinkType::accepts` holds one to. It is
/// copied into `text` and ended with a nought; where `text` is too small,
/// as much as fits is copied, cut where a character starts, so that what is
/// copied is still UTF-8.
///
/// # Arguments
///
/// * `data`       - The datum's bytes.
/// * `length`     - How many bytes `data` holds.
/// * `most`       - The most its type states, `string(<most>)`, or
///                  `SIZE_MAX` for a `string` that states none.
/// * `text`       - Where the text is written.
/// * `text_bytes` - How many bytes `text` holds, the nought among them.
/// * `cut`        - Where 1 is written where the text was cut, 0 where
///                  not.
///
/// # Returns
///
/// 0, or -1 where the datum is not UTF-8, is longer than `most`, `text`
/// holds no byte, or an argument is NULL.
///
/// # Safety
///
/// As [`tcs_decision_on`], and `text` holds `text_bytes` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn tcs_string_in(
    data: *const u8,
    length: usize,
    most: usize,
    text: *mut c_char,
    text_bytes: usize,
    cut: *mut c_int,
) -> c_int {
    guard(-1, || {
        let cut = out_of(cut, "cut")?;
        let data = bytes_of(data, length)?;
        if text.is_null() || text_bytes == 0 {
            return Err(fail(format_args!(
                "text is NULL or holds no byte, and the nought that ends \
                 the text needs one"
            )));
        }
        let most = if most == usize::MAX {
            None
        } else {
            Some(u32::try_from(most).map_err(|_| {
                fail(format_args!(
                    "a string's most is at most {} bytes, and {most} was \
                     given",
                    u32::MAX
                ))
            })?)
        };
        LinkType::Basic(Basic::String(most))
            .accepts(data)
            .map_err(fail)?;
        // As much as fits beside the nought, backed off to where a
        // character starts: a byte 10xxxxxx continues one.
        let mut fits = data.len().min(text_bytes - 1);
        while fits < data.len() && data[fits] & 0xc0 == 0x80 {
            fits -= 1;
        }
        // SAFETY: the caller gives text_bytes writable bytes at text, and
        // fits is less than text_bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), text.cast(), fits);
            *text.add(fits) = 0;
        }
        *cut = c_int::from(fits < data.len());
        Ok(0)
    })
}

/// Reads the bytes of a whole number, most significant first.
///
/// # Arguments
///
/// * `data`  - The datum.
/// * `width` - How many bytes it should be.
///
/// # Returns
///
/// The number's bits.
///
/// # Errors
///
/// What [`fail`] makes of a width that is not 1, 2, 4 or 8, or a datum that
/// is not that width.
fn whole_of(data: &[u8], width: usize) -> Result<u64, Failed> {
    if ![1, 2, 4, 8].contains(&width) {
        return Err(fail(format_args!(
            "a whole number is 1, 2, 4 or 8 bytes, and {width} was asked for"
        )));
    }
    if data.len() != width {
        return Err(fail(format_args!(
            "the datum is {} bytes, and a whole number of {width} was asked \
             for",
            data.len()
        )));
    }
    let mut bytes = [0u8; 8];
    bytes[8 - width..].copy_from_slice(data);
    Ok(u64::from_be_bytes(bytes))
}

/// Reads bytes from C.
///
/// # Arguments
///
/// * `data`   - The bytes.
/// * `length` - How many there are.
///
/// # Returns
///
/// The bytes, borrowed from C.
///
/// # Errors
///
/// `Failed`, its reason left for [`tcs_last_error`], where `data` is NULL
/// and `length` is not 0.
///
/// # Safety
///
/// `data` NULL with `length` 0, or `length` readable bytes.
unsafe fn bytes_of<'a>(
    data: *const u8,
    length: usize,
) -> Result<&'a [u8], Failed> {
    if length == 0 {
        Ok(&[])
    } else if data.is_null() {
        Err(fail("the data is NULL"))
    } else {
        Ok(std::slice::from_raw_parts(data, length))
    }
}

// ---- A consolidator's datum ------------------------------------------------

/// A consolidator's layout, by which its datum is taken apart, and room to
/// take one apart in: see `tcsprotocol::consolidation`.
pub struct tcs_consolidation {
    /// How its datum is laid out, from the configuration.
    layout: Layout,
    /// Each input's name as C reads it, in the order of its `world-in`.
    names: Vec<CString>,
    /// Each input's type as C reads it, `u16` or `string(8)`, in the same
    /// order.
    types: Vec<CString>,
    /// Where each input's value is put by an unpack, end to end: room for
    /// every one at its most. It holds the last until the next.
    values: Vec<u8>,
    /// Where each input's value is: in `values` after an unpack, in the
    /// datum while text is written.
    spans: Vec<std::ops::Range<usize>>,
    /// The text [`tcs_consolidation_text`] writes, kept so that its room is
    /// made once and reused.
    text: String,
}

/// What the header's `tcs_member` is.
#[repr(C)]
pub struct tcs_member {
    input: *const c_char,
    data: *const u8,
    length: usize,
}

/// Opens the layout of the consolidator called `node`.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `node`          - The consolidator's name.
///
/// # Returns
///
/// The consolidation, or NULL where there is no such node, it is not a
/// consolidator, or its layout does not work out.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`]; `node` NULL or a
/// NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn tcs_consolidation_open(
    configuration: *const tcs_configuration,
    node: *const c_char,
) -> *mut tcs_consolidation {
    guard(std::ptr::null_mut(), || {
        let configuration = handle_of(configuration, "the configuration")?;
        let name = text_of(node, "the consolidator's name")?;
        let graph = &configuration.graph;
        let found = graph.node(name).ok_or_else(|| {
            fail(format_args!(
                "{}: there is no node called \"{name}\"",
                configuration.path.display()
            ))
        })?;
        let (_, layout) = Layout::of_node(graph, found)
            .ok_or_else(|| {
                fail(format_args!(
                    "{}: \"{name}\" is not a consolidator",
                    configuration.path.display()
                ))
            })?
            .map_err(|why| {
                fail(format_args!(
                    "{}: \"{name}\" (consolidator): {why}",
                    configuration.path.display()
                ))
            })?;
        // Allocates, once, at startup: the handle, which outlives this call,
        // the inputs' names and types, and the room every unpack and every
        // text is made in.
        let c_text = |text: &str| {
            CString::new(text.replace('\0', " ")).unwrap_or_default()
        };
        let names = layout.inputs.iter().map(|i| c_text(&i.name)).collect();
        let types = layout
            .inputs
            .iter()
            .map(|i| c_text(&i.kind.to_string()))
            .collect();
        let values = vec![0; layout.largest_link_bytes()];
        let spans = vec![0..0; layout.inputs.len()];
        Ok(Box::into_raw(Box::new(tcs_consolidation {
            layout,
            names,
            types,
            values,
            spans,
            text: String::new(),
        })))
    })
}

/// How many inputs a consolidation has.
///
/// # Arguments
///
/// * `consolidation` - The consolidation.
///
/// # Returns
///
/// The count, or 0 where `consolidation` is NULL.
///
/// # Safety
///
/// `consolidation` NULL or made by `tcs_consolidation_open` and not yet
/// closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_consolidation_inputs(
    consolidation: *const tcs_consolidation,
) -> usize {
    guard(0, || {
        Ok(handle_of(consolidation, "the consolidation")?.names.len())
    })
}

/// The name of an input of a consolidation.
///
/// # Arguments
///
/// * `consolidation` - The consolidation.
/// * `at`            - The input's place in its `world-in`, from 0.
///
/// # Returns
///
/// The name, held by the consolidation, or NULL past its last input.
///
/// # Safety
///
/// As [`tcs_consolidation_inputs`].
#[no_mangle]
pub unsafe extern "C" fn tcs_consolidation_input(
    consolidation: *const tcs_consolidation,
    at: usize,
) -> *const c_char {
    guard(std::ptr::null(), || {
        let held = handle_of(consolidation, "the consolidation")?;
        Ok(held.names.get(at).map_or(std::ptr::null(), |n| n.as_ptr()))
    })
}

/// The type of an input of a consolidation, as a configuration writes it.
///
/// # Arguments
///
/// * `consolidation` - The consolidation.
/// * `at`            - The input's place in its `world-in`, from 0.
///
/// # Returns
///
/// The type, `u16` or `string(8)`, held by the consolidation, or NULL past
/// its last input.
///
/// # Safety
///
/// As [`tcs_consolidation_inputs`].
#[no_mangle]
pub unsafe extern "C" fn tcs_consolidation_type(
    consolidation: *const tcs_consolidation,
    at: usize,
) -> *const c_char {
    guard(std::ptr::null(), || {
        let held = handle_of(consolidation, "the consolidation")?;
        Ok(held.types.get(at).map_or(std::ptr::null(), |t| t.as_ptr()))
    })
}

/// Takes a consolidator's datum apart into each input's value, allocating
/// nothing: each as its source sends it on a link, a string or bytes back
/// in its place from the datum's end.
///
/// # Arguments
///
/// * `consolidation` - The consolidation.
/// * `datum`         - The datum, as `tcs_gateway_receive` gave it.
/// * `length`        - Its length.
/// * `members`       - Where each input's name and value are written, in
///                     the order of its `world-in`; the values are the
///                     consolidation's, good until the next unpack.
/// * `count`         - How many `members` holds: at least
///                     [`tcs_consolidation_inputs`].
///
/// # Returns
///
/// How many members were written, or -1 where the datum is not one the
/// layout can have made, or `members` is too short.
///
/// # Safety
///
/// `consolidation` as [`tcs_consolidation_inputs`], used from one thread at
/// a time; `datum` readable for `length` bytes; `members` writable for
/// `count`.
#[no_mangle]
pub unsafe extern "C" fn tcs_consolidation_unpack(
    consolidation: *mut tcs_consolidation,
    datum: *const u8,
    length: usize,
    members: *mut tcs_member,
    count: usize,
) -> c_int {
    guard(-1, || {
        let held = handle_of_mut(consolidation, "the consolidation")?;
        let datum = bytes_of(datum, length)?;
        let inputs = held.names.len();
        if count < inputs || members.is_null() {
            return Err(fail(format_args!(
                "room for {count} members, and the consolidation has {inputs}"
            )));
        }
        held.layout
            .unpack_into(datum, &mut held.values, &mut held.spans)
            .map_err(fail)?;
        let out = std::slice::from_raw_parts_mut(members, inputs);
        for ((member, name), span) in
            out.iter_mut().zip(&held.names).zip(&held.spans)
        {
            *member = tcs_member {
                input: name.as_ptr(),
                data: held.values[span.clone()].as_ptr(),
                length: span.len(),
            };
        }
        Ok(c_int::try_from(inputs).unwrap_or(c_int::MAX))
    })
}

/// Writes a consolidator's datum as text, as `snprintf` does: each member
/// `input=value`, as a consolidator's `defaults` writes a default, in the
/// order of its `world-in`, `between` between them.
///
/// # Arguments
///
/// * `consolidation` - The consolidation.
/// * `datum`         - The datum, as `tcs_gateway_receive` gave it.
/// * `length`        - Its length.
/// * `between`       - What goes between members: " " for a line, "\n"
///                     for a member to a line.
/// * `out`           - Where the text is written, or NULL to ask only its
///                     length.
/// * `size`          - How many bytes `out` holds, its NUL included.
///
/// # Returns
///
/// The text's length, without its NUL, which is all of it where it is less
/// than `size`; or -1 where the datum is not one the layout can have made.
///
/// # Safety
///
/// `consolidation` as [`tcs_consolidation_unpack`]; `datum` readable for
/// `length` bytes; `between` NULL or a NUL-terminated string; `out` NULL or
/// writable for `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn tcs_consolidation_text(
    consolidation: *mut tcs_consolidation,
    datum: *const u8,
    length: usize,
    between: *const c_char,
    out: *mut c_char,
    size: usize,
) -> i64 {
    guard(-1, || {
        let held = handle_of_mut(consolidation, "the consolidation")?;
        let datum = bytes_of(datum, length)?;
        let between = text_of(between, "what goes between members")?;
        // Allocates only while the text grows past the longest it has been:
        // its room is kept from one call to the next.
        held.text.clear();
        held.layout
            .write_text(datum, &mut held.spans, between, &mut held.text)
            .map_err(fail)?;
        // A NUL in a string member would end the text early for C: a space,
        // in place.
        // SAFETY: a NUL and a space are each one byte, and neither is part
        // of any other character, so the text stays UTF-8.
        for byte in unsafe { held.text.as_bytes_mut() } {
            if *byte == 0 {
                *byte = b' ';
            }
        }
        Ok(written(held.text.as_bytes(), out, size))
    })
}

/// Close a consolidation.
///
/// # Safety
///
/// `consolidation` NULL or made by `tcs_consolidation_open` and not yet
/// closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_consolidation_close(
    consolidation: *mut tcs_consolidation,
) {
    if !consolidation.is_null() {
        drop(Box::from_raw(consolidation));
    }
}

// ---- Data up to the vehicle -------------------------------------------------

/// The way up to a gateway node: where it binds aboard.
pub struct tcs_uplink {
    uplink: Uplink,
}

/// Opens the way up to the gateway node called `gateway`, gated by the
/// station's match for commanding.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `gateway`       - The gateway node's name.
///
/// # Returns
///
/// The uplink, or NULL where there is no such gateway node, it binds no
/// address and port aboard, or no socket can be made to send from.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`]; `gateway` NULL or a
/// NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn tcs_uplink_open(
    configuration: *const tcs_configuration,
    gateway: *const c_char,
) -> *mut tcs_uplink {
    guard(std::ptr::null_mut(), || {
        let configuration = handle_of(configuration, "the configuration")?;
        let name = text_of(gateway, "the gateway node's name")?;
        let mut uplink =
            Uplink::open(&configuration.graph, name).map_err(|e| {
                fail(format_args!("{}: {e}", configuration.path.display()))
            })?;
        // Sent only while the station is matched for commanding, as its
        // client's commands are: what goes up drives an actuator.
        uplink.gated_by(configuration.matched.clone());
        // Allocates, once, at startup: the handle, which outlives this call.
        Ok(Box::into_raw(Box::new(tcs_uplink { uplink })))
    })
}

/// Sends one datum up to the gateway node, in one datagram.
///
/// # Arguments
///
/// * `uplink` - The uplink.
/// * `data`   - The datum's bytes.
/// * `length` - How many bytes `data` holds.
///
/// # Returns
///
/// 0 once it has gone, or -1 where it was not sent: the station is not
/// matched for commanding, the socket would not send it, or an argument is
/// NULL.
///
/// # Safety
///
/// `uplink` NULL or made by `tcs_uplink_open` and not yet closed, used from
/// one thread at a time; `data` as `bytes_of`.
#[no_mangle]
pub unsafe extern "C" fn tcs_uplink_send(
    uplink: *mut tcs_uplink,
    data: *const u8,
    length: usize,
) -> c_int {
    guard(-1, || {
        let up = handle_of_mut(uplink, "the uplink")?;
        let data = bytes_of(data, length)?;
        // Allocates, in tcsmoc, only where it is not sent, to say why.
        // Copied here into a fixed buffer.
        up.uplink.send(data).map_err(fail)?;
        Ok(0)
    })
}

/// Close an uplink.
///
/// # Safety
///
/// `uplink` NULL or made by `tcs_uplink_open` and not yet closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_uplink_close(uplink: *mut tcs_uplink) {
    if !uplink.is_null() {
        drop(Box::from_raw(uplink));
    }
}

// ---- Commands ---------------------------------------------------------------

/// Numbers a status as the header's `tcs_status` does: as the link does,
/// by [`CommandStatus::number`], a status this build does not know by the
/// number it came as.
///
/// # Arguments
///
/// * `status` - The status.
///
/// # Returns
///
/// Its number, 0 to 255.
fn status_number(status: CommandStatus) -> c_int {
    c_int::from(status.number())
}

/// Names a status.
///
/// # Arguments
///
/// * `status` - The status's number, as `tcs_status` numbers it.
///
/// # Returns
///
/// "Success", "NotFound" and so on, or "" for a number that is no status
/// this build knows -- a refusal all the same, which a station says by its
/// number; static.
#[no_mangle]
pub extern "C" fn tcs_status_name(status: c_int) -> *const c_char {
    let name: &'static CStr = match status {
        0 => c"Success",
        1 => c"Failure",
        2 => c"InvalidCommand",
        3 => c"InvalidParameter",
        4 => c"NotArmed",
        5 => c"NotFound",
        6 => c"AlreadyExists",
        7 => c"Timeout",
        9 => c"Stale",
        10 => c"Unmatched",
        _ => c"",
    };
    name.as_ptr()
}

/// The ground's end of the two command links, and the digest a CONNECT
/// is answered against.
pub struct tcs_client {
    client: TcsClient,
    digest: ConfigDigest,
    /// Why the vehicle refused the last SET_NODE, or nothing: see
    /// [`tcs_client_reason`].
    reason: Text<TEXT_BYTES>,
}

/// Opens the command links the configuration states.
///
/// # Arguments
///
/// * `configuration` - The configuration, which must have a tcspecial
///                     section.
///
/// # Returns
///
/// The client, or NULL where the configuration names no command link or the
/// links cannot be opened.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`].
#[no_mangle]
pub unsafe extern "C" fn tcs_client_open(
    configuration: *const tcs_configuration,
) -> *mut tcs_client {
    guard(std::ptr::null_mut(), || {
        let configuration = handle_of(configuration, "the configuration")?;
        let place = configuration.path.display();
        let links = command_links_of(&configuration.graph)
            .map_err(|e| fail(format_args!("{place}: {e}")))?
            .ok_or_else(|| {
                fail(format_args!(
                    "{place} has no tcspecial section, so names no command link"
                ))
            })?;
        let client = TcsClient::open(&links, configuration.matched.clone())
            .map_err(|e| fail(format_args!("{place}: {e}")))?;
        // Allocates, once, at startup: the handle, which outlives this call,
        // and the client's two links.
        Ok(Box::into_raw(Box::new(tcs_client {
            client,
            digest: configuration.digest,
            reason: Text::EMPTY,
        })))
    })
}

// The commands below allocate nothing of their own in tcsmoc: each is
// packed into the connection's own buffer and its answer read into fixed room,
// as the link's packets are. What allocates is the error message, where there
// is one.

/// Sends CONNECT, and says whether the vehicle is flying this
/// configuration.
///
/// # Arguments
///
/// * `client` - The client.
/// * `agrees` - Where 1 is written when the vehicle's digest is this
///              configuration's, 0 when it is not.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// `client` NULL or made by `tcs_client_open` and not yet closed, used from
/// one thread at a time; `agrees` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_connect(
    client: *mut tcs_client,
    agrees: *mut c_int,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let out = out_of(agrees, "agrees")?;
        let (_, theirs) = link
            .client
            .connect(link.digest)
            .map_err(|e| fail(format_args!("CONNECT: {e}")))?;
        *out = c_int::from(theirs == link.digest);
        Ok(0)
    })
}

/// Sends PING.
///
/// # Arguments
///
/// * `client` - The client.
///
/// # Returns
///
/// 0 when it was answered, or -1 on an error.
///
/// # Safety
///
/// `client` as [`tcs_client_connect`].
#[no_mangle]
pub unsafe extern "C" fn tcs_client_ping(client: *mut tcs_client) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        link.client
            .ping()
            .map_err(|e| fail(format_args!("PING: {e}")))?;
        Ok(0)
    })
}

/// Starts or stops a node, with START_NODE or STOP_NODE.
///
/// # Arguments
///
/// * `client` - The client.
/// * `node`   - The node's id.
/// * `status` - Where what the vehicle answered is written.
/// * `start`  - Whether to start the node; it is stopped where not.
///
/// # Returns
///
/// 0, or -1 on an error, among them an answer about another node than the
/// one asked about.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `status` NULL or writable.
unsafe fn command_a_node(
    client: *mut tcs_client,
    node: u32,
    status: *mut c_int,
    start: bool,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let out = out_of(status, "the status")?;
        let verb = if start { "START_NODE" } else { "STOP_NODE" };
        let asked = NodeId(node);
        let answer = if start {
            link.client.start_node(asked)
        } else {
            link.client.stop_node(asked)
        };
        let (answered, about) =
            answer.map_err(|e| fail(format_args!("{verb} {node}: {e}")))?;
        if about != asked {
            return Err(fail(format_args!(
                "{verb} {node} was answered about node {}: the two ends are \
                 not reading the same configuration",
                about.0
            )));
        }
        *out = status_number(answered);
        Ok(0)
    })
}

/// Start a node.
///
/// # Safety
///
/// As `command_a_node`.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_start_node(
    client: *mut tcs_client,
    node: u32,
    status: *mut c_int,
) -> c_int {
    command_a_node(client, node, status, true)
}

/// Stop a node.
///
/// # Safety
///
/// As `command_a_node`.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_stop_node(
    client: *mut tcs_client,
    node: u32,
    status: *mut c_int,
) -> c_int {
    command_a_node(client, node, status, false)
}

/// Sends QUERY_NODE, to ask what a node is doing.
///
/// # Arguments
///
/// * `client`  - The client.
/// * `node`    - The node's id.
/// * `status`  - Where what the vehicle answered is written.
/// * `enabled` - Where 1 is written when the node is running, 0 when not.
/// * `thread`  - Where the error number of the node's thread is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `status`, `enabled` and `thread` NULL or
/// writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_query_node(
    client: *mut tcs_client,
    node: u32,
    status: *mut c_int,
    enabled: *mut c_int,
    thread: *mut c_int,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let status_out = out_of(status, "the status")?;
        let enabled_out = out_of(enabled, "enabled")?;
        let thread_out = out_of(thread, "the thread")?;
        let (answered, said) = link
            .client
            .query_node(NodeId(node))
            .map_err(|e| fail(format_args!("QUERY_NODE {node}: {e}")))?;
        *status_out = status_number(answered);
        *enabled_out = c_int::from(said.enabled);
        *thread_out = c_int::from(said.thread.to_u16());
        Ok(0)
    })
}

/// Closes the command links and frees the client.
///
/// # Arguments
///
/// * `client` - The client, or NULL to do nothing.
///
/// # Safety
///
/// `client` NULL or made by `tcs_client_open` and not yet closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_close(client: *mut tcs_client) {
    if !client.is_null() {
        let mut link = Box::from_raw(client);
        let _ = link.client.close();
    }
}

/// Sends RESTART_ARM, to arm a restart.
///
/// # Arguments
///
/// * `client` - The client.
/// * `key`    - The key, which the RESTART that follows must carry.
/// * `target` - The checksum of the configuration to restart onto, as 64
///              lower-case hex digits, or NULL for this configuration's.
/// * `status` - Where what the vehicle answered is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `target` NULL or a NUL-terminated string;
/// `status` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_restart_arm(
    client: *mut tcs_client,
    key: u64,
    target: *const c_char,
    status: *mut c_int,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let out = out_of(status, "the status")?;
        let target = target_of(target, link.digest)?;
        let answered = link
            .client
            .restart_arm(ArmKey(key), target)
            .map_err(|e| fail(format_args!("RESTART_ARM: {e}")))?;
        *out = status_number(answered);
        Ok(0)
    })
}

/// Sends RESTART, to restart the vehicle.
///
/// # Arguments
///
/// * `client` - The client.
/// * `key`    - The key the last RESTART_ARM armed the restart with.
/// * `target` - The checksum the last RESTART_ARM carried, as 64 lower-case
///              hex digits, or NULL for this configuration's.
/// * `status` - Where what the vehicle answered is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_client_restart_arm`].
#[no_mangle]
pub unsafe extern "C" fn tcs_client_restart(
    client: *mut tcs_client,
    key: u64,
    target: *const c_char,
    status: *mut c_int,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let out = out_of(status, "the status")?;
        let target = target_of(target, link.digest)?;
        let answered = link
            .client
            .restart(ArmKey(key), target)
            .map_err(|e| fail(format_args!("RESTART: {e}")))?;
        *out = status_number(answered);
        Ok(0)
    })
}

/// Reads the target checksum a RESTART_ARM or a RESTART is given from C.
///
/// # Arguments
///
/// * `target` - 64 lower-case hex digits, or NULL.
/// * `ours`   - This configuration's checksum, which NULL means: a plain
///              restart, onto what the vehicle is running.
///
/// # Returns
///
/// The checksum.
///
/// # Errors
///
/// `Failed`, its reason left for [`tcs_last_error`], where `target` is not
/// UTF-8 or not a checksum.
///
/// # Safety
///
/// `target` is NULL or points to a NUL-terminated string.
unsafe fn target_of(
    target: *const c_char,
    ours: ConfigDigest,
) -> Result<ConfigDigest, Failed> {
    if target.is_null() {
        return Ok(ours);
    }
    let said = text_of(target, "the target checksum")?;
    ConfigDigest::of_hex(said).ok_or_else(|| {
        fail(format_args!(
            "the target checksum is \"{said}\", which is not one: give the \
             64 lower-case hex digits tcs-verify prints for the configuration \
             to restart onto, or NULL for this configuration's"
        ))
    })
}

/// Writes a setting's value as SET_NODE carries it: a datum of the type the
/// configuration sets the attribute as, in that type's own encoding, read
/// from text as an operator types it -- a thermostat's setpoint, `293.15`, as
/// four bytes of micro-kelvin. See `tcsprotocol::graph::settings`.
///
/// # Arguments
///
/// * `configuration` - The configuration.
/// * `node`          - The node's name.
/// * `attribute`     - The attribute's name.
/// * `text`          - The value, as text.
/// * `value`         - Where the value is written: room for
///                     `TCS_VALUE_BYTES`.
/// * `length`        - Where how many bytes it is is written.
///
/// # Returns
///
/// 0, or -1 where the node takes no such setting, the text is not a value of
/// its type, or an argument is NULL.
///
/// # Safety
///
/// `configuration` NULL or one [`tcs_configuration_open`] gave and not yet
/// closed; `node`, `attribute` and `text` NULL or NUL-terminated strings;
/// `value` NULL or writable for `TCS_VALUE_BYTES`; `length` NULL or
/// writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_configuration_setting(
    configuration: *const tcs_configuration,
    node: *const c_char,
    attribute: *const c_char,
    text: *const c_char,
    value: *mut u8,
    length: *mut usize,
) -> c_int {
    guard(-1, || {
        let configuration = handle_of(configuration, "the configuration")?;
        let node = text_of(node, "the node's name")?;
        let attribute = text_of(attribute, "the attribute's name")?;
        let text = text_of(text, "the value")?;
        let out = out_of(length, "the length")?;
        if value.is_null() {
            return Err(fail("the value is NULL"));
        }
        // Allocates: a station turns what an operator typed into a value
        // as it is typed, and not as data moves.
        let encoded = tcsprotocol::graph::settings::encoded(
            &configuration.graph,
            node,
            attribute,
            text,
        )
        .map_err(fail)?;
        if encoded.len() > tcsprotocol::VALUE_BYTES {
            return Err(fail(format_args!(
                "{} bytes are more than a SET_NODE carries",
                encoded.len()
            )));
        }
        // SAFETY: the caller gives room for TCS_VALUE_BYTES at `value`,
        // which `encoded` is no longer than, and it is not NULL.
        unsafe {
            std::ptr::copy_nonoverlapping(
                encoded.as_ptr(),
                value,
                encoded.len(),
            );
        }
        *out = encoded.len();
        Ok(0)
    })
}

/// Sends SET_NODE, to set an attribute of a node, and keeps the vehicle's
/// reason for [`tcs_client_reason`].
///
/// # Arguments
///
/// * `client`    - The client.
/// * `node`      - The node's id.
/// * `attribute` - The attribute's name.
/// * `value`     - The value's bytes: a datum of the attribute's type, in
///                 its own encoding, as [`tcs_configuration_setting`]
///                 writes it from text.
/// * `length`    - How many bytes `value` holds.
/// * `status`    - Where what the vehicle answered is written.
///
/// # Returns
///
/// 0, or -1 on an error, among them an answer about another node than the
/// one asked about.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `attribute` NULL or a NUL-terminated string;
/// `value` NULL with `length` 0, or `length` readable bytes; `status` NULL
/// or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_set_node(
    client: *mut tcs_client,
    node: u32,
    attribute: *const c_char,
    value: *const u8,
    length: usize,
    status: *mut c_int,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let attribute = text_of(attribute, "the attribute")?;
        let out = out_of(status, "the status")?;
        let value: &[u8] = if length == 0 {
            &[]
        } else if value.is_null() {
            return Err(fail("the value is NULL"));
        } else {
            std::slice::from_raw_parts(value, length)
        };
        let asked = NodeId(node);
        // Nothing until there is an answer, so that a SET_NODE that never got
        // one does not leave the last one's reason looking like its own.
        link.reason.set("");
        let (answered, about, reason) =
            link.client.set_node(asked, attribute, value).map_err(|e| {
                fail(format_args!("SET_NODE {node} {attribute}: {e}"))
            })?;
        link.reason.set(reason);
        if about != asked {
            return Err(fail(format_args!(
                "SET_NODE {node} was answered about node {}: the two ends \
                 are not reading the same configuration",
                about.0
            )));
        }
        *out = status_number(answered);
        Ok(0)
    })
}

/// Why the vehicle refused the last SET_NODE this client sent, or "" where it
/// did not.
///
/// # Safety
///
/// `client` is a handle [`tcs_client_open`] returned and not yet closed. The
/// text is the client's, good until the next SET_NODE on it.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_reason(
    client: *const tcs_client,
) -> *const c_char {
    guard(std::ptr::null(), || {
        Ok(handle_of(client, "the client")?.reason.as_ptr())
    })
}

/// What the header's `tcs_sample` is.
#[repr(C)]
pub struct tcs_sample {
    moved: c_int,
    at_micros: i64,
    total: u32,
    length: u8,
    bytes: [u8; DH_SAMPLE_BYTES],
}

impl tcs_sample {
    /// Copies a sample into the header's form.
    ///
    /// # Arguments
    ///
    /// * `sample` - The sample, as the vehicle answered it.
    ///
    /// # Returns
    ///
    /// The same sample, with its time in microseconds since 1970 or 0 where
    /// nothing has moved.
    fn of(sample: &DHSample) -> tcs_sample {
        tcs_sample {
            moved: c_int::from(sample.time.is_some()),
            at_micros: sample
                .time
                .map_or(0, |at| i64::try_from(at.micros()).unwrap_or(i64::MAX)),
            total: sample.total,
            length: sample.len,
            bytes: sample.bytes,
        }
    }
}

/// Sends QUERY_NODE_SAMPLE, to ask for the last datum a node took and the
/// last it gave.
///
/// # Arguments
///
/// * `client` - The client.
/// * `node`   - The node's id.
/// * `status` - Where what the vehicle answered is written.
/// * `taken`  - Where the last datum the node took is written.
/// * `given`  - Where the last datum the node gave is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `status`, `taken` and `given` NULL or
/// writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_query_node_sample(
    client: *mut tcs_client,
    node: u32,
    status: *mut c_int,
    taken: *mut tcs_sample,
    given: *mut tcs_sample,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let status_out = out_of(status, "the status")?;
        let taken_out = out_of(taken, "taken")?;
        let given_out = out_of(given, "given")?;
        let (answered, took, gave) = link
            .client
            .query_node_sample(NodeId(node))
            .map_err(|e| fail(format_args!("QUERY_NODE_SAMPLE {node}: {e}")))?;
        *status_out = status_number(answered);
        *taken_out = tcs_sample::of(&took);
        *given_out = tcs_sample::of(&gave);
        Ok(0)
    })
}

/// What the header's `tcs_thread` is.
#[repr(C)]
pub struct tcs_thread {
    role: c_int,
    node: u32,
    stack: u32,
    deepest: u32,
    built: u32,
}

/// What the header's `tcs_memory` is.
#[repr(C)]
pub struct tcs_memory {
    mapped: u64,
    resident: u64,
    locked: u64,
    lock_limit: u64,
    code: u64,
    libraries: u64,
    main_stack: u64,
    heap_in_use: u64,
    heap_free: u64,
    large_blocks: u64,
}

/// Names a thread's role, as the header's `tcs_thread_role_name` says.
///
/// # Arguments
///
/// * `role` - The role's number.
///
/// # Returns
///
/// Its name, or "" for a number this library does not know: static.
#[no_mangle]
pub extern "C" fn tcs_thread_role_name(role: c_int) -> *const c_char {
    let name: &'static CStr = match u8::try_from(role).map(ThreadRole::from_u8)
    {
        Ok(ThreadRole::Main) => c"main",
        Ok(ThreadRole::Signals) => c"signals",
        Ok(ThreadRole::Commands) => c"commands",
        Ok(ThreadRole::Beacons) => c"beacons",
        Ok(ThreadRole::Segsend) => c"segsend",
        Ok(ThreadRole::Node) => c"node",
        Ok(ThreadRole::GroundLink) => c"ground link",
        Ok(ThreadRole::Unknown(_)) | Err(_) => c"",
    };
    name.as_ptr()
}

/// What the header's `tcs_vehicle_status` is: of each thing the vehicle's
/// status answers for, an error number.
#[repr(C)]
pub struct tcs_vehicle_status {
    /// segsend, the program each filled telemetry log segment is handed to.
    segsend: c_int,
    /// The thread that takes SIGINT and SIGTERM.
    signals: c_int,
    /// The nodes' threads.
    nodes: c_int,
}

/// Reads an error number C was handed.
///
/// # Arguments
///
/// * `number` - The number.
///
/// # Returns
///
/// The error number, or `None` for one this library does not know.
fn error_number_of(number: c_int) -> Option<ErrorNumber> {
    u16::try_from(number).ok().and_then(ErrorNumber::from_u16)
}

/// Names an error number, as the header's `tcs_error_number_name` says.
///
/// # Arguments
///
/// * `number` - The error number.
///
/// # Returns
///
/// Its name, or "" for a number this library does not know: static.
#[no_mangle]
pub extern "C" fn tcs_error_number_name(number: c_int) -> *const c_char {
    error_number_of(number)
        .map_or(c"", ErrorNumber::c_name)
        .as_ptr()
}

/// Says what an error number means, as the header's
/// `tcs_error_number_meaning` says.
///
/// # Arguments
///
/// * `number` - The error number.
///
/// # Returns
///
/// The words, or "" for a number this library does not know: static.
#[no_mangle]
pub extern "C" fn tcs_error_number_meaning(number: c_int) -> *const c_char {
    error_number_of(number)
        .map_or(c"", ErrorNumber::c_meaning)
        .as_ptr()
}

/// Sends QUERY_VERSION, a fixed command, to ask the vehicle's build version.
///
/// # Arguments
///
/// * `client` - The client.
/// * `status` - Where what the vehicle answered is written.
/// * `major`  - Where the major version is written.
/// * `minor`  - Where the minor version is written.
/// * `patch`  - Where the patch version is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `status`, `major`, `minor` and `patch` NULL
/// or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_query_version(
    client: *mut tcs_client,
    status: *mut c_int,
    major: *mut c_int,
    minor: *mut c_int,
    patch: *mut c_int,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let status_out = out_of(status, "the status")?;
        let major_out = out_of(major, "the major version")?;
        let minor_out = out_of(minor, "the minor version")?;
        let patch_out = out_of(patch, "the patch version")?;
        let (answered, version) = link
            .client
            .query_version()
            .map_err(|e| fail(format_args!("QUERY_VERSION: {e}")))?;
        *status_out = status_number(answered);
        *major_out = c_int::from(version.major);
        *minor_out = c_int::from(version.minor);
        *patch_out = c_int::from(version.patch);
        Ok(0)
    })
}

/// Sends QUERY_STATUS_VERSION, a fixed command, to ask the layout of the
/// vehicle's QUERY_STATUS answer, by number.
///
/// # Arguments
///
/// * `client`         - The client.
/// * `status`         - Where what the vehicle answered is written.
/// * `status_version` - Where the number is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `status` and `status_version` NULL or
/// writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_query_status_version(
    client: *mut tcs_client,
    status: *mut c_int,
    status_version: *mut c_int,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let status_out = out_of(status, "the status")?;
        let number_out = out_of(status_version, "the status version")?;
        let (answered, number) = link
            .client
            .query_status_version()
            .map_err(|e| fail(format_args!("QUERY_STATUS_VERSION: {e}")))?;
        *status_out = status_number(answered);
        *number_out = c_int::from(number);
        Ok(0)
    })
}

/// Sends QUERY_STATUS, to ask what is wrong with what the vehicle runs
/// beside its nodes.
///
/// # Arguments
///
/// * `client`  - The client.
/// * `status`  - Where what the vehicle answered is written.
/// * `vehicle` - Where the vehicle's status is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `status` and `vehicle` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_query_status(
    client: *mut tcs_client,
    status: *mut c_int,
    vehicle: *mut tcs_vehicle_status,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let status_out = out_of(status, "the status")?;
        let vehicle_out = out_of(vehicle, "the vehicle's status")?;
        let (answered, said) = link
            .client
            .query_status()
            .map_err(|e| fail(format_args!("QUERY_STATUS: {e}")))?;
        *status_out = status_number(answered);
        *vehicle_out = tcs_vehicle_status {
            segsend: c_int::from(said.segsend.to_u16()),
            signals: c_int::from(said.signals.to_u16()),
            nodes: c_int::from(said.nodes.to_u16()),
        };
        Ok(0)
    })
}

/// Sends QUERY_THREADS, to ask what tcspecial's threads are for and how deep
/// each has been into its stack.
///
/// # Arguments
///
/// * `client`  - The client.
/// * `first`   - The position of the first thread to tell of.
/// * `status`  - Where what the vehicle answered is written.
/// * `memory`  - Where the memory the whole process has is written.
/// * `total`   - Where how many threads the vehicle has is written.
/// * `threads` - Where the threads are written: room for
///               `TCS_THREADS_PER_ANSWER`.
/// * `told`    - Where how many of `threads` were written is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `status`, `memory`, `total` and `told` NULL
/// or writable, and `threads` NULL or room for `TCS_THREADS_PER_ANSWER`.
#[no_mangle]
pub unsafe extern "C" fn tcs_client_query_threads(
    client: *mut tcs_client,
    first: u32,
    status: *mut c_int,
    memory: *mut tcs_memory,
    total: *mut u32,
    threads: *mut tcs_thread,
    told: *mut usize,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let status_out = out_of(status, "the status")?;
        let memory_out = out_of(memory, "the memory")?;
        let total_out = out_of(total, "the total")?;
        let told_out = out_of(told, "told")?;
        if threads.is_null() {
            return Err(fail("the threads is NULL"));
        }
        let (answered, has, all, them) = link
            .client
            .query_threads(first)
            .map_err(|e| fail(format_args!("QUERY_THREADS {first}: {e}")))?;
        // SAFETY: the caller gives room for TCS_THREADS_PER_ANSWER, and an
        // answer tells of no more.
        let room = std::slice::from_raw_parts_mut(threads, THREADS_PER_ANSWER);
        for (slot, thread) in room.iter_mut().zip(them.iter()) {
            *slot = tcs_thread {
                role: c_int::from(thread.role.to_u8()),
                node: thread.node.0,
                stack: thread.stack,
                deepest: thread.deepest,
                built: thread.built,
            };
        }
        *status_out = status_number(answered);
        *memory_out = tcs_memory {
            mapped: has.mapped,
            resident: has.resident,
            locked: has.locked,
            lock_limit: has.lock_limit,
            code: has.code,
            libraries: has.libraries,
            main_stack: has.main_stack,
            heap_in_use: has.heap_in_use,
            heap_free: has.heap_free,
            large_blocks: has.large_blocks,
        };
        *total_out = all;
        *told_out = them.len().min(THREADS_PER_ANSWER);
        Ok(0)
    })
}

/// What the header's `tcs_consolidator_counts` is.
#[repr(C)]
pub struct tcs_consolidator_counts {
    sent: u64,
    sent_all_new: u64,
    sent_interval: u64,
    sent_moc: u64,
    refused: u64,
}

/// What the header's `tcs_input_counts` is.
#[repr(C)]
pub struct tcs_input_counts {
    held: u64,
    none: u64,
}

/// Sends QUERY_CONSOLIDATOR, to ask what a consolidator has sent and how
/// often each of its inputs went into a datum held or as its default.
///
/// # Arguments
///
/// * `client` - The client.
/// * `node`   - The consolidator's node id.
/// * `first`  - The position of the first input to tell of.
/// * `status` - Where what the vehicle answered is written.
/// * `counts` - Where what it has sent is written.
/// * `total`  - Where how many inputs it has is written.
/// * `inputs` - Where the inputs' counts are written: room for
///              `TCS_INPUTS_PER_ANSWER`.
/// * `told`   - Where how many of `inputs` were written is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_client_connect`]; `status`, `counts`, `total` and `told` NULL
/// or writable, and `inputs` NULL or room for `TCS_INPUTS_PER_ANSWER`.
//
// Eight, as tcs_client_query_threads has seven: what is asked, and where
// each part of the answer goes.
#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn tcs_client_query_consolidator(
    client: *mut tcs_client,
    node: u32,
    first: u32,
    status: *mut c_int,
    counts: *mut tcs_consolidator_counts,
    total: *mut u32,
    inputs: *mut tcs_input_counts,
    told: *mut usize,
) -> c_int {
    guard(-1, || {
        let link = handle_of_mut(client, "the client")?;
        let status_out = out_of(status, "the status")?;
        let counts_out = out_of(counts, "the counts")?;
        let total_out = out_of(total, "the total")?;
        let told_out = out_of(told, "told")?;
        if inputs.is_null() {
            return Err(fail("the inputs is NULL"));
        }
        let (answered, has, all, them) = link
            .client
            .query_consolidator(NodeId(node), first)
            .map_err(|e| {
                fail(format_args!("QUERY_CONSOLIDATOR {node} {first}: {e}"))
            })?;
        // SAFETY: the caller gives room for TCS_INPUTS_PER_ANSWER, and an
        // answer tells of no more.
        let room = std::slice::from_raw_parts_mut(inputs, INPUTS_PER_ANSWER);
        for (slot, input) in room.iter_mut().zip(them.iter()) {
            *slot = tcs_input_counts {
                held: input.held,
                none: input.none,
            };
        }
        *status_out = status_number(answered);
        *counts_out = tcs_consolidator_counts {
            sent: has.sent,
            sent_all_new: has.sent_all_new,
            sent_interval: has.sent_interval,
            sent_moc: has.sent_moc,
            refused: has.refused,
        };
        *total_out = all;
        *told_out = them.len().min(INPUTS_PER_ANSWER);
        Ok(0)
    })
}

// ---- Pinging a ping node ----------------------------------------------------

/// What the header's `tcs_exchange` is.
#[repr(C)]
pub struct tcs_exchange {
    sent: c_int,
    sent_at: i64,
    answered: c_int,
    received_at: i64,
    answered_at: i64,
    round_trip: i64,
    up: i64,
    down: i64,
}

/// A ping node's way up and down, and what came of the last ping.
pub struct tcs_pinger {
    uplink: Uplink,
    pinger: Pinger,
    node: CString,
    gateway: CString,
    sent: Text<TEXT_BYTES>,
    received: Text<TEXT_BYTES>,
}

/// Nanoseconds since the epoch, as the header gives a time.
fn nanos(at: Option<Duration>) -> i64 {
    at.map_or(0, |at| i64::try_from(at.as_nanos()).unwrap_or(i64::MAX))
}

/// A length of time in nanoseconds, as the header gives one.
fn length(nanoseconds: Option<i128>) -> i64 {
    nanoseconds.map_or(0, |n| {
        i64::try_from(n).unwrap_or(if n < 0 { i64::MIN } else { i64::MAX })
    })
}

/// Now, by this machine's clock, as a ping is timed.
fn now() -> Result<Duration, Failed> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| fail("this machine's clock reads before 1970"))
}

/// Opens a way to ping the configuration's ping node the ground can reach
/// both ways whose name sorts first: see [`route_of`].
///
/// # Arguments
///
/// * `configuration` - The configuration.
///
/// # Returns
///
/// The pinger, or NULL where there is no such ping node or its gateway node's
/// uplink cannot be opened.
///
/// # Safety
///
/// `configuration` as [`tcs_configuration_digest`].
#[no_mangle]
pub unsafe extern "C" fn tcs_pinger_open(
    configuration: *const tcs_configuration,
) -> *mut tcs_pinger {
    guard(std::ptr::null_mut(), || {
        let configuration = handle_of(configuration, "the configuration")?;
        let place = configuration.path.display();
        let route = route_of(&configuration.graph).ok_or_else(|| {
            fail(format_args!(
                "{place} has no ping node the ground can reach both ways, \
                 through a gateway node that binds an address aboard"
            ))
        })?;
        let uplink = Uplink::open(&configuration.graph, &route.gateway)
            .map_err(|e| fail(format_args!("{place}: {e}")))?;
        let mut sent = Text::EMPTY;
        sent.set(NO_MESSAGE);
        let mut received = Text::EMPTY;
        received.set(NO_MESSAGE);
        // Allocates, once, at startup: the handle, which outlives this call,
        // and the two nodes' names, read by every ping after.
        Ok(Box::into_raw(Box::new(tcs_pinger {
            uplink,
            pinger: Pinger::new(),
            node: CString::new(route.node).unwrap_or_default(),
            gateway: CString::new(route.gateway).unwrap_or_default(),
            sent,
            received,
        })))
    })
}

/// The ping node's name.
///
/// # Safety
///
/// `pinger` NULL or made by `tcs_pinger_open` and not yet closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_pinger_node(
    pinger: *const tcs_pinger,
) -> *const c_char {
    guard(std::ptr::null(), || {
        Ok(handle_of(pinger, "the pinger")?.node.as_ptr())
    })
}

/// The gateway node's name.
///
/// # Safety
///
/// As [`tcs_pinger_node`].
#[no_mangle]
pub unsafe extern "C" fn tcs_pinger_gateway(
    pinger: *const tcs_pinger,
) -> *const c_char {
    guard(std::ptr::null(), || {
        Ok(handle_of(pinger, "the pinger")?.gateway.as_ptr())
    })
}

/// Sends the next ping, stamped with this machine's clock.
///
/// # Arguments
///
/// * `pinger` - The pinger.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_pinger_node`], used from one thread at a time.
#[no_mangle]
pub unsafe extern "C" fn tcs_pinger_ping(pinger: *mut tcs_pinger) -> c_int {
    guard(-1, || {
        let ping = handle_of_mut(pinger, "the pinger")?;
        let message = ping.pinger.ping(now()?).map_err(fail)?;
        ping.uplink.send(message.as_bytes()).map_err(fail)?;
        ping.sent.set(message);
        Ok(0)
    })
}

/// Folds in what the ping node sent down.
///
/// # Arguments
///
/// * `pinger` - The pinger.
/// * `data`   - The datum's bytes.
/// * `length` - How many bytes `data` holds.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_pinger_ping`]; `data` NULL with `length` 0, or `length` readable
/// bytes.
#[no_mangle]
pub unsafe extern "C" fn tcs_pinger_answered(
    pinger: *mut tcs_pinger,
    data: *const u8,
    length: usize,
) -> c_int {
    guard(-1, || {
        let ping = handle_of_mut(pinger, "the pinger")?;
        let data: &[u8] = if length == 0 {
            &[]
        } else if data.is_null() {
            return Err(fail("the data is NULL"));
        } else {
            std::slice::from_raw_parts(data, length)
        };
        // Allocates, in tcsmoc, only where what arrived is not an answer,
        // to say why. Copied here into a fixed buffer.
        ping.pinger.answered(data, now()?);
        ping.received.set(
            ping.pinger
                .exchange()
                .received
                .as_deref()
                .unwrap_or(NO_MESSAGE),
        );
        Ok(0)
    })
}

/// Says what there is to know of the pings now.
///
/// # Arguments
///
/// * `pinger`   - The pinger.
/// * `exchange` - Where it is written.
///
/// # Returns
///
/// 0, or -1 on an error.
///
/// # Safety
///
/// As [`tcs_pinger_node`]; `exchange` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn tcs_pinger_exchange(
    pinger: *const tcs_pinger,
    exchange: *mut tcs_exchange,
) -> c_int {
    guard(-1, || {
        let ping = handle_of(pinger, "the pinger")?;
        let out = out_of(exchange, "the exchange")?;
        let known = ping.pinger.exchange();
        *out = tcs_exchange {
            sent: c_int::from(known.sent_at.is_some()),
            sent_at: nanos(known.sent_at),
            answered: c_int::from(known.received_at.is_some()),
            received_at: nanos(known.received_at),
            answered_at: nanos(known.answered_at),
            round_trip: length(known.round_trip()),
            up: length(known.up()),
            down: length(known.down()),
        };
        Ok(0)
    })
}

/// The last ping sent, as text.
///
/// # Safety
///
/// As [`tcs_pinger_node`].
#[no_mangle]
pub unsafe extern "C" fn tcs_pinger_sent(
    pinger: *const tcs_pinger,
) -> *const c_char {
    guard(std::ptr::null(), || {
        Ok(handle_of(pinger, "the pinger")?.sent.as_ptr())
    })
}

/// The last thing received, as text.
///
/// # Safety
///
/// As [`tcs_pinger_node`].
#[no_mangle]
pub unsafe extern "C" fn tcs_pinger_received(
    pinger: *const tcs_pinger,
) -> *const c_char {
    guard(std::ptr::null(), || {
        Ok(handle_of(pinger, "the pinger")?.received.as_ptr())
    })
}

/// Stop pinging.
///
/// # Safety
///
/// `pinger` NULL or made by `tcs_pinger_open` and not yet closed.
#[no_mangle]
pub unsafe extern "C" fn tcs_pinger_close(pinger: *mut tcs_pinger) {
    if !pinger.is_null() {
        drop(Box::from_raw(pinger));
    }
}

#[cfg(test)]
mod tests {
    /// The record lists are tcsprotocol's: an I2C device's setup and reads
    /// are, a listed attribute such as send is not, and NULL is refused,
    /// saying so.
    #[test]
    fn the_record_lists_are_tcsprotocols() {
        use super::*;
        use crate::reading::tcs_is_record_list;

        for (attribute, answer) in
            [(c"setup", 1), (c"reads", 1), (c"send", 0), (c"address", 0)]
        {
            // SAFETY: a NUL-terminated string.
            let said = unsafe { tcs_is_record_list(attribute.as_ptr()) };
            assert_eq!(said, answer, "{attribute:?}");
        }
        // SAFETY: NULL, which the function refuses.
        assert_eq!(unsafe { tcs_is_record_list(std::ptr::null()) }, -1);
        // SAFETY: this thread's error buffer, which `Text` keeps terminated
        // and which lives as long as the thread.
        let why = unsafe { CStr::from_ptr(tcs_last_error()) };
        assert!(why.to_string_lossy().contains("NULL"), "{why:?}");
    }

    /// A value from C reads as the vehicle writes one, and a datum of
    /// another width is refused, saying what a value is.
    #[test]
    fn a_value_reads_as_the_vehicle_writes_it() {
        use super::*;

        let written = tcsprotocol::node::vehicle::compute::value_bytes(
            293.15,
            Unit::Kelvin,
        )
        .expect("a value");
        let mut kelvin = 0.0;
        // SAFETY: four readable bytes, and a writable double.
        let read = unsafe {
            tcs_value_kelvin(written.as_ptr(), written.len(), &mut kelvin)
        };
        assert_eq!(read, 0);
        assert!((kelvin - 293.15).abs() < 1e-6, "{kelvin}");

        // SAFETY: one readable byte, and a writable double.
        let read = unsafe { tcs_value_kelvin(b"1".as_ptr(), 1, &mut kelvin) };
        assert_eq!(read, -1);
        // SAFETY: this thread's error buffer, which `Text` keeps terminated
        // and which lives as long as the thread.
        let why = unsafe { CStr::from_ptr(tcs_last_error()) };
        assert!(why.to_string_lossy().contains("micro-kelvin"), "{why:?}");
    }

    /// A decision from C reads as the vehicle writes one, and anything else
    /// is refused, saying what a decision is.
    #[test]
    fn a_decision_reads_as_the_vehicle_writes_it() {
        use super::*;

        let mut on = -1;
        for (written, said) in [(&[1u8][..], 1), (&[0u8][..], 0)] {
            // SAFETY: readable bytes, and a writable int.
            let read = unsafe {
                tcs_decision_on(written.as_ptr(), written.len(), &mut on)
            };
            assert_eq!((read, on), (0, said), "{written:?}");
        }

        let value = tcsprotocol::node::vehicle::compute::value_bytes(
            293.15,
            Unit::Kelvin,
        )
        .expect("a value");
        // SAFETY: four readable bytes, and a writable int.
        let read =
            unsafe { tcs_decision_on(value.as_ptr(), value.len(), &mut on) };
        assert_eq!(read, -1);
        // SAFETY: this thread's error buffer, which `Text` keeps terminated
        // and which lives as long as the thread.
        let why = unsafe { CStr::from_ptr(tcs_last_error()) };
        assert!(why.to_string_lossy().contains("not a decision"), "{why:?}");
    }

    /// A whole number from C reads as its type's own layout, signed or not,
    /// and one of another width is refused.
    #[test]
    fn a_whole_number_reads_as_its_type_lays_it_out() {
        use super::*;

        let mut unsigned = 0u64;
        // SAFETY: readable bytes, and a writable number.
        let read = unsafe {
            tcs_unsigned_in([0x01, 0x02].as_ptr(), 2, 2, &mut unsigned)
        };
        assert_eq!((read, unsigned), (0, 0x0102));

        let mut signed = 0i64;
        // SAFETY: as above.
        let read =
            unsafe { tcs_signed_in([0xff, 0xfe].as_ptr(), 2, 2, &mut signed) };
        assert_eq!((read, signed), (0, -2));
        // SAFETY: as above.
        let read = unsafe {
            tcs_signed_in((-5i64).to_be_bytes().as_ptr(), 8, 8, &mut signed)
        };
        assert_eq!((read, signed), (0, -5));

        for (length, width) in [(3, 2), (3, 3)] {
            // SAFETY: as above, three readable bytes.
            let read = unsafe {
                tcs_unsigned_in(
                    [1, 2, 3].as_ptr(),
                    length,
                    width,
                    &mut unsigned,
                )
            };
            assert_eq!(read, -1, "{length} {width}");
        }
    }

    /// Text reads into a buffer ended with a nought, held to UTF-8 and to
    /// its type's most; a buffer too small takes as much as fits, cut
    /// where a character starts, and says it was cut.
    #[test]
    fn text_reads_cut_at_a_character_where_it_does_not_fit() {
        use super::*;

        let mut text = [0 as c_char; 8];
        let mut cut = -1;
        let read =
            |data: &[u8], most: usize, text: &mut [c_char], cut: &mut c_int| {
                // SAFETY: readable bytes, a writable buffer of its length, and a
                // writable flag.
                unsafe {
                    tcs_string_in(
                        data.as_ptr(),
                        data.len(),
                        most,
                        text.as_mut_ptr(),
                        text.len(),
                        cut,
                    )
                }
            };
        let said = |text: &[c_char]| {
            // SAFETY: tcs_string_in ended it with a nought.
            unsafe { CStr::from_ptr(text.as_ptr()) }
                .to_str()
                .expect("UTF-8")
                .to_string()
        };
        assert_eq!(read(b"pump", 16, &mut text, &mut cut), 0);
        assert_eq!((said(&text), cut), ("pump".to_string(), 0));
        assert_eq!(read(b"pump", usize::MAX, &mut text, &mut cut), 0);
        // Seven bytes fit beside the nought; the seventh would split the
        // second "é", so six are kept.
        assert_eq!(read("abcdéé".as_bytes(), 16, &mut text, &mut cut), 0);
        assert_eq!((said(&text), cut), ("abcdé".to_string(), 1));
        assert_eq!(read(b"pump!", 4, &mut text, &mut cut), -1, "past its most");
        assert_eq!(
            read(&[0xff, 0xfe], 16, &mut text, &mut cut),
            -1,
            "not UTF-8"
        );
        assert_eq!(read(b"pump", 16, &mut [], &mut cut), -1, "no room");
    }

    /// A float reads as IEEE 754 lays it out, most significant byte first,
    /// an f32 widened exactly; one of another width, or a width no float
    /// has, is refused.
    #[test]
    fn a_float_reads_as_its_type_lays_it_out() {
        use super::*;

        let mut value = 0f64;
        // SAFETY: readable bytes, and a writable number.
        let read = unsafe {
            tcs_float_in(1.5f32.to_be_bytes().as_ptr(), 4, 4, &mut value)
        };
        assert_eq!((read, value), (0, 1.5));
        // SAFETY: as above.
        let read = unsafe {
            tcs_float_in(0.1f32.to_be_bytes().as_ptr(), 4, 4, &mut value)
        };
        assert_eq!((read, value), (0, f64::from(0.1f32)));
        // SAFETY: as above.
        let read = unsafe {
            tcs_float_in((-2.25f64).to_be_bytes().as_ptr(), 8, 8, &mut value)
        };
        assert_eq!((read, value), (0, -2.25));

        for (length, width) in [(4, 8), (8, 4), (2, 2)] {
            // SAFETY: as above, eight readable bytes.
            let read = unsafe {
                tcs_float_in([0u8; 8].as_ptr(), length, width, &mut value)
            };
            assert_eq!(read, -1, "{length} {width}");
        }
    }

    /// What unit a node's values are in is the configuration's, and a value
    /// reads back in it; a node that sends none has none, and a unit that
    /// is not one is refused.
    #[test]
    fn a_value_reads_in_the_unit_the_configuration_says() {
        use super::*;

        let path = CString::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/thermostat/thermostat.ytcs"
        ))
        .expect("a path");
        // SAFETY: a NUL-terminated path that outlives the call.
        let configuration = unsafe { tcs_configuration_open(path.as_ptr()) };
        assert!(!configuration.is_null(), "the example opens");
        for (node, wanted) in [
            (c"consensus_temp", Some("K")),
            (c"thermostat", None),
            (c"temp_1", None),
        ] {
            let mut symbol: *const c_char = c"unset".as_ptr();
            // SAFETY: a live configuration, a NUL-terminated name and a
            // writable pointer.
            let said = unsafe {
                tcs_configuration_value_unit(
                    configuration,
                    node.as_ptr(),
                    &mut symbol,
                )
            };
            assert_eq!(said, 0, "{node:?}");
            let got = (!symbol.is_null()).then(|| {
                // SAFETY: a symbol from c_symbol, terminated and static.
                unsafe { CStr::from_ptr(symbol) }.to_str().expect("text")
            });
            assert_eq!(got, wanted, "{node:?}");
        }
        // SAFETY: made by tcs_configuration_open and not yet closed.
        unsafe { tcs_configuration_close(configuration) };

        let volts =
            tcsprotocol::node::vehicle::compute::value_bytes(28.5, Unit::Volt)
                .expect("a voltage");
        let mut read = 0.0;
        // SAFETY: a terminated unit, four readable bytes, a writable double.
        let said = unsafe {
            tcs_value_in(c"V".as_ptr(), volts.as_ptr(), volts.len(), &mut read)
        };
        assert_eq!(said, 0);
        assert!((read - 28.5).abs() < 1e-9, "{read}");
        // SAFETY: as above.
        let said = unsafe {
            tcs_value_in(
                c"furlongs".as_ptr(),
                volts.as_ptr(),
                volts.len(),
                &mut read,
            )
        };
        assert_eq!(said, -1, "not a unit");
    }

    /// A setting's value is written as its type: the thermostat's setpoint
    /// as a kelvin, four bytes of micro-kelvin; and what the node does not
    /// take, or text that is not a value, is refused.
    #[test]
    fn a_setting_is_written_as_its_type() {
        use super::*;

        let path = CString::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/thermostat/thermostat.ytcs"
        ))
        .expect("a path");
        // SAFETY: a NUL-terminated path that outlives the call.
        let configuration = unsafe { tcs_configuration_open(path.as_ptr()) };
        assert!(!configuration.is_null(), "the example opens");
        let mut value = [0u8; tcsprotocol::VALUE_BYTES];
        let mut length = 0usize;
        for (attribute, text, wanted) in [
            (c"setpoint", c"293.15", 0),
            (c"setpoint", c"warm", -1),
            (c"type-out", c"1", -1),
        ] {
            // SAFETY: a live configuration, NUL-terminated strings, room for
            // VALUE_BYTES and a writable length.
            let said = unsafe {
                tcs_configuration_setting(
                    configuration,
                    c"thermostat".as_ptr(),
                    attribute.as_ptr(),
                    text.as_ptr(),
                    value.as_mut_ptr(),
                    &mut length,
                )
            };
            assert_eq!(said, wanted, "{attribute:?} {text:?}");
        }
        // SAFETY: made by tcs_configuration_open and not yet closed.
        unsafe { tcs_configuration_close(configuration) };
        let kelvin = tcsprotocol::node::vehicle::compute::value_bytes(
            293.15,
            Unit::Kelvin,
        )
        .expect("a temperature");
        assert_eq!(&value[..length], kelvin);
    }

    /// Which nodes send values is the configuration's: in the thermostat
    /// example, a conversion and the vote do, the thermostat and a sensor
    /// do not, and a node it lacks is refused.
    #[test]
    fn a_node_sends_values_as_the_configuration_says() {
        use super::*;

        let path = CString::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/thermostat/thermostat.ytcs"
        ))
        .expect("a path");
        // SAFETY: a NUL-terminated path that outlives the call.
        let configuration = unsafe { tcs_configuration_open(path.as_ptr()) };
        assert!(!configuration.is_null(), "the example opens");
        for (node, sends) in [
            (c"to_k1", 1),
            (c"consensus_temp", 1),
            (c"thermostat", 0),
            (c"temp_1", 0),
        ] {
            let mut values = -1;
            // SAFETY: a live configuration, a NUL-terminated name and a
            // writable int.
            let said = unsafe {
                tcs_configuration_sends_values(
                    configuration,
                    node.as_ptr(),
                    &mut values,
                )
            };
            assert_eq!((said, values), (0, sends), "{node:?}");
        }
        let mut values = -1;
        // SAFETY: as above.
        let said = unsafe {
            tcs_configuration_sends_values(
                configuration,
                c"nobody".as_ptr(),
                &mut values,
            )
        };
        assert_eq!(said, -1);
        // SAFETY: made by tcs_configuration_open and not yet closed.
        unsafe { tcs_configuration_close(configuration) };
    }

    /// Which nodes send decisions is the configuration's too: in the
    /// thermostat example, the thermostat does, and a conversion and a
    /// sensor do not.
    #[test]
    fn a_node_sends_decisions_as_the_configuration_says() {
        use super::*;

        let path = CString::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/fprime/fprime.ytcs"
        ))
        .expect("a path");
        // SAFETY: a NUL-terminated path that outlives the call.
        let configuration = unsafe { tcs_configuration_open(path.as_ptr()) };
        assert!(!configuration.is_null(), "the example opens");
        // A thermostat sending a boolean sends decisions; one sending a
        // whole number, as the thermostat example's does to its switches,
        // sends that number.
        for (node, sends) in [
            (c"heater_wanted", 1),
            (c"zone_temp", 0),
            (c"thermometer", 0),
        ] {
            let mut decisions = -1;
            // SAFETY: a live configuration, a NUL-terminated name and a
            // writable int.
            let said = unsafe {
                tcs_configuration_sends_decisions(
                    configuration,
                    node.as_ptr(),
                    &mut decisions,
                )
            };
            assert_eq!((said, decisions), (0, sends), "{node:?}");
        }
        // SAFETY: made by tcs_configuration_open and not yet closed.
        unsafe { tcs_configuration_close(configuration) };
    }

    /// A restart's target from C: NULL is this configuration's checksum, 64
    /// lower-case hex digits are that checksum, and anything else is refused
    /// with a reason saying what to give.
    #[test]
    fn a_target_from_c_is_null_or_a_checksum() {
        use super::*;

        let ours = ConfigDigest([0x5a; 32]);
        // SAFETY: NULL, and NUL-terminated literals.
        unsafe {
            assert_eq!(target_of(std::ptr::null(), ours).ok(), Some(ours));
            let other = c"0123456789abcdef0123456789abcdef\
                0123456789abcdef0123456789abcdef";
            assert_eq!(
                target_of(other.as_ptr(), ours).ok().map(|d| d.to_string()),
                Some("0123456789abcdef".repeat(4))
            );
            assert!(target_of(c"ping.ytcs".as_ptr(), ours).is_err());
            assert!(target_of(
                c"0123456789ABCDEF0123456789ABCDEF".as_ptr(),
                ours
            )
            .is_err());
            let why = CStr::from_ptr(tcs_last_error()).to_string_lossy();
            assert!(why.contains("64 lower-case hex digits"), "{why}");
        }
    }
    use super::*;

    /// The words the header promises are the library's own: Stage::label
    /// and CommandStatus's names, every one, in the header's numbering.
    #[test]
    fn the_names_are_the_librarys() {
        for stage in
            [Stage::Unheard, Stage::Heard, Stage::Aging, Stage::Waiting]
        {
            // SAFETY: from_ptr needs a NUL-terminated string that outlives
            // the borrow. tcs_stage_label returns a C string literal, which
            // is terminated and 'static, for every number.
            let said =
                unsafe { CStr::from_ptr(tcs_stage_label(stage_number(stage))) };
            assert_eq!(said.to_str(), Ok(stage.label()));
        }
        for status in [
            CommandStatus::Success,
            CommandStatus::Failure,
            CommandStatus::InvalidCommand,
            CommandStatus::InvalidParameter,
            CommandStatus::NotArmed,
            CommandStatus::NotFound,
            CommandStatus::AlreadyExists,
            CommandStatus::Timeout,
        ] {
            // SAFETY: as above: tcs_status_name returns a C string literal.
            let said = unsafe {
                CStr::from_ptr(tcs_status_name(status_number(status)))
            };
            assert_eq!(said.to_str(), Ok(format!("{status:?}").as_str()));
        }
    }

    /// A NULL or a file that is not there is an error with a reason, and not
    /// a crash.
    #[test]
    fn what_cannot_be_done_is_said() {
        // SAFETY: tcs_configuration_open needs NULL or a NUL-terminated
        // string, and this is NULL.
        let none = unsafe { tcs_configuration_open(std::ptr::null()) };
        assert!(none.is_null());
        // SAFETY: from_ptr needs a NUL-terminated string that outlives the
        // borrow. tcs_last_error points into this thread's error buffer,
        // which lives as long as the thread and which `Text` keeps
        // terminated; nothing writes it again while `why` is in use.
        let why = unsafe { CStr::from_ptr(tcs_last_error()) };
        assert!(why.to_str().unwrap().contains("NULL"), "{why:?}");

        let missing = CString::new("/nonexistent/tcs.ytcs").unwrap();
        // SAFETY: a CString is NUL-terminated, and `missing` outlives the
        // call.
        let none = unsafe { tcs_configuration_open(missing.as_ptr()) };
        assert!(none.is_null());
        // SAFETY: as for the first `why`.
        let why = unsafe { CStr::from_ptr(tcs_last_error()) };
        assert!(
            why.to_str().unwrap().contains("/nonexistent/tcs.ytcs"),
            "{why:?}"
        );

        // Closing nothing is nothing.
        //
        // SAFETY: each `_close` takes NULL or a handle of its own kind not
        // yet closed, and each is given NULL.
        unsafe {
            tcs_configuration_close(std::ptr::null_mut());
            tcs_beacons_close(std::ptr::null_mut());
            tcs_gateway_close(std::ptr::null_mut());
            tcs_client_close(std::ptr::null_mut());
            tcs_pinger_close(std::ptr::null_mut());
            tcs_beacons_waker_close(std::ptr::null_mut());
            tcs_uplink_close(std::ptr::null_mut());
        }

        // Nor is there a waker of no watch, or a wakeup from no waker.
        //
        // SAFETY: each takes NULL or a live handle of its kind, and is given
        // NULL.
        unsafe {
            assert!(tcs_beacons_waker_open(std::ptr::null()).is_null());
            assert_eq!(tcs_beacons_wake(std::ptr::null()), -1);
        }
    }

    /// Text that fits is held whole; text that does not is cut at a
    /// character and ends "...", NUL-terminated either way; and a NUL in it
    /// is a space.
    #[test]
    fn a_buffer_holds_what_fits_and_says_where_it_was_cut() {
        let mut text: Text<8> = Text::EMPTY;
        text.set("hello");
        assert_eq!(text.as_str(), "hello");
        assert_eq!(text.bytes[5], 0);

        // Seven bytes of room: four of the text and the mark.
        text.set("hello world");
        assert_eq!(text.as_str(), "hell...");
        assert_eq!(text.bytes[7], 0);

        // Never in the middle of a character: "é" is two bytes.
        text.set("aaéééé");
        assert_eq!(text.as_str(), "aaé...");

        text.set("a\0b");
        assert_eq!(text.as_str(), "a b");

        // Written in pieces, as a message is put together, and cut once.
        text.set(format_args!("{}{}{}", "abc", "def", "ghi"));
        assert_eq!(text.as_str(), "abcd...");
    }

    /// A pass with more to say than there is room for keeps what fits and
    /// says how many were left out.
    #[test]
    fn too_many_remarks_are_counted_rather_than_lost() {
        let mut notes = Notes::EMPTY;
        notes.set(&["one".to_string(), "two".to_string()]);
        assert_eq!(notes.count, 2);
        assert_eq!(notes.get(1).map(Text::as_str), Some("two"));
        assert!(notes.get(2).is_none(), "nothing past what was said");

        let many: Vec<String> = (1..=MAX_REMARKS + 3)
            .map(|n| format!("remark {n}"))
            .collect();
        notes.set(&many);
        assert_eq!(notes.count, MAX_REMARKS);
        assert_eq!(notes.get(0).map(Text::as_str), Some("remark 1"));
        assert_eq!(
            notes.get(MAX_REMARKS - 1).map(Text::as_str),
            Some("... and 4 more")
        );
    }

    /// The sizes the header states are the sizes this holds to.
    #[test]
    fn the_header_states_these_sizes() {
        let header = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("include/tcsmoc-c.h"),
        )
        .expect("the header reads");
        for (name, size) in [
            ("TCS_ERROR_BYTES", ERROR_BYTES),
            ("TCS_TEXT_BYTES", TEXT_BYTES),
            ("TCS_DIGEST_TEXT_BYTES", DIGEST_TEXT_BYTES),
            ("TCS_MAX_REMARKS", MAX_REMARKS),
            ("TCS_SAMPLE_BYTES", DH_SAMPLE_BYTES),
            ("TCS_ATTRIBUTE_BYTES", tcsprotocol::ATTRIBUTE_BYTES),
            ("TCS_VALUE_BYTES", tcsprotocol::VALUE_BYTES),
            ("TCS_THREADS_PER_ANSWER", THREADS_PER_ANSWER),
            ("TCS_INPUTS_PER_ANSWER", INPUTS_PER_ANSWER),
        ] {
            let line = format!("#define {name} {size}");
            assert!(header.contains(&line), "the header has no \"{line}\"");
        }
        let no_node =
            format!("#define TCS_NO_NODE {:#X}u", tcsprotocol::NO_NODE.0)
                .replace("0X", "0x");
        assert!(header.contains(&no_node), "the header has no \"{no_node}\"");
    }

    /// Every role the header names has the number and the name the protocol
    /// gives it.
    #[test]
    fn the_header_states_the_thread_roles() {
        let header = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("include/tcsmoc-c.h"),
        )
        .expect("the header reads");
        for (name, role) in [
            ("MAIN", ThreadRole::Main),
            ("SIGNALS", ThreadRole::Signals),
            ("COMMANDS", ThreadRole::Commands),
            ("BEACONS", ThreadRole::Beacons),
            ("SEGSEND", ThreadRole::Segsend),
            ("NODE", ThreadRole::Node),
            ("GROUND_LINK", ThreadRole::GroundLink),
        ] {
            let line = format!("TCS_THREAD_{name} = {}", role.to_u8());
            assert!(header.contains(&line), "the header has no \"{line}\"");
            // SAFETY: tcs_thread_role_name returns a C string literal.
            let said = unsafe {
                CStr::from_ptr(tcs_thread_role_name(c_int::from(role.to_u8())))
            };
            assert_eq!(said.to_str(), Ok(role.as_str()));
        }
        // SAFETY: as above.
        let unknown = unsafe { CStr::from_ptr(tcs_thread_role_name(200)) };
        assert_eq!(unknown.to_bytes(), b"");
    }
}
