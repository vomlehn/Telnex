//! The TCSpecial Flight Executive (tcspecial): spacecraft command interpreter
//! and data handler manager
//!
//! The Flight Executive is flight software: it runs on the spacecraft and
//! manages communication between ground operations and devices.

pub mod beacon_send;
/// Finding a program tcspecial runs, beside its own executable.
pub mod beside;
// What the binary is: see command_line::main.
pub mod command_line;
pub mod config;
pub mod endpoint;
pub mod exclusive;
// The checks that no test code is flying, before the first beacon.
pub mod flight_checks;
pub mod node;
pub mod runtime;
pub mod segsend;
pub mod state;
pub mod telemetry_log;
// The visual window, which never flies: see the `visual` feature.
#[cfg(feature = "visual")]
pub mod visual;

pub use beacon_send::*;
pub use config::*;
pub use endpoint::*;
#[cfg(feature = "device-file")]
pub use node::device::device_file::*;
#[cfg(feature = "i2c")]
pub use node::device::i2c::*;
#[cfg(feature = "raw")]
pub use node::device::network::raw::*;
pub use node::device::network::tcp::*;
pub use node::device::network::udp::*;
#[cfg(target_os = "linux")]
pub use node::device::network::unix::*;
pub use node::device::network::*;
#[cfg(feature = "serial")]
pub use node::device::serial::*;
#[cfg(feature = "spi")]
pub use node::device::spi::*;
pub use telemetry_log::*;

/// Names one of the programs the tests run, kept in `tests/programs`.
///
/// Fixed files, never written while the tests run, because a program a
/// test writes and then runs can be refused: `exec` answers `Text file
/// busy` while anything holds the file open for writing, and a fork made
/// by another test's thread while the file is being written holds a copy
/// of the writing descriptor until that fork's own `exec`. The guard
/// `tcsos::process` keeps sees only the starts made through it, and not a
/// fork made by the standard library's `Command` used directly or by
/// another library, whereas a file nobody writes cannot be busy. A test that needs a program under a name of its own, or a place
/// of its own, links to one of these.
///
/// # Arguments
///
/// * `name` - The program's file name in `tests/programs`.
///
/// # Returns
///
/// Its path.
#[cfg(test)]
pub(crate) fn test_program(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/programs")
        .join(name)
}
