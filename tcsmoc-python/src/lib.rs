//! The bridge from Python to tcsprotocol and tcsmoc: the extension module
//! `tcsprotocol._rust`.
//!
//! A rule about what a beacon, a ping or a configuration says is stated
//! once, in Rust, and the Python ground packages call it here rather than
//! saying it again: the Python in `python/` is only the shape a Python
//! program is handed things in. Each submodule is one Rust module's
//! bridge, named after it -- `tcsprotocol._rust.beacon` is
//! `tcsprotocol::beacon` -- and holds functions and constants only, taking
//! and giving Python's own types (bytes, str, int, tuple), so that what a
//! Python class looks like is said once, in the Python.
//!
//! Times cross as whole nanoseconds since the UNIX epoch, as Python's
//! `time.time_ns` gives them; a configuration's and a link digest as
//! thirty-two bytes, a SHA-256's, and an interface's as sixteen; versions
//! as a tuple of three numbers. A Rust error becomes the Python exception its
//! module names, or `ValueError`, carrying the Rust's own words.

use pyo3::prelude::*;

mod band;
mod beacon;
mod cfs;
mod configuration;
mod count;
mod fixed;
mod form;
mod interface;
mod memory;
mod ping;
mod sbn;
mod simulation;
mod time;
mod watch;

/// Takes a digest of `N` bytes from Python: a configuration's or a link
/// digest, of [`tcsprotocol::config_digest::DIGEST_BYTES`], or an
/// interface's, of [`tcsprotocol::interface::INTERFACE_DIGEST_BYTES`].
///
/// # Arguments
///
/// * `what`  - Whose digest it is, for the message if it is not one.
/// * `bytes` - The bytes Python gave.
///
/// # Returns
///
/// The bytes.
///
/// # Errors
///
/// `ValueError` if `bytes` is not `N` bytes long.
pub(crate) fn digest<const N: usize>(
    what: &str,
    bytes: &[u8],
) -> PyResult<[u8; N]> {
    bytes.try_into().map_err(|_| {
        pyo3::exceptions::PyValueError::new_err(format!(
            "{what} is {} bytes, and a digest is {N}",
            bytes.len()
        ))
    })
}

/// Makes the module, with a submodule for each Rust module it bridges.
///
/// # Arguments
///
/// * `module` - The module Python is making, `tcsprotocol._rust`.
///
/// # Returns
///
/// Nothing; the submodules are added to `module`.
///
/// # Errors
///
/// A Python error if a submodule cannot be made or added.
#[pymodule]
#[pyo3(name = "_rust")]
fn tcsprotocol_rust(module: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = module.py();
    module.add_submodule(&band::module(py)?)?;
    module.add_submodule(&beacon::module(py)?)?;
    module.add_submodule(&cfs::module(py)?)?;
    module.add_submodule(&configuration::module(py)?)?;
    module.add_submodule(&count::module(py)?)?;
    module.add_submodule(&fixed::module(py)?)?;
    module.add_submodule(&form::module(py)?)?;
    module.add_submodule(&interface::module(py)?)?;
    module.add_submodule(&memory::module(py)?)?;
    module.add_submodule(&ping::module(py)?)?;
    module.add_submodule(&sbn::module(py)?)?;
    module.add_submodule(&simulation::module(py)?)?;
    module.add_submodule(&watch::module(py)?)?;
    Ok(())
}
