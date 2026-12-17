//! `tcsprotocol._rust.beacon`: the beacon, as it goes on the link, read and
//! packed by `tcsprotocol::beacon`.
//!
//! `python/tcsprotocol/beacon.py` holds what a beacon says as a dataclass
//! and calls these to read and pack one, in the field order the dataclass
//! has: the sequence number, the version, the configuration's digest, the
//! restart flag, the interface, the link digest, the flight check, the
//! memory flag and the status flag.

use pyo3::create_exception;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

use tcsprotocol::graph::link_table::LinkDigest;
use tcsprotocol::interface::InterfaceDigest;
use tcsprotocol::{
    Beacon, ConfigDigest, ConfigVersion, FlightCheck, ASK_STATUS_FLAG,
    BEACON_BYTES, BEACON_NAME, FLIGHT_CHECK, LOCKED_FLAG, NORMAL_FLAG,
    RESTART_FLAG, STATUS_OK_FLAG, TEST_CHECK, UNLOCKED_FLAG,
};

create_exception!(
    tcsprotocol.beacon,
    BeaconError,
    PyValueError,
    "Why a datagram is not a beacon."
);

/// What a beacon says, as Python is handed it: the sequence number, the
/// version as major, minor and patch, the configuration's digest, the
/// restart flag, the interface, the link digest, whether the flight
/// check found no test code, whether the sender's memory is locked, and
/// whether the ground should ask its status.
type Fields<'py> = (
    u32,
    (u8, u8, u8),
    Bound<'py, PyBytes>,
    bool,
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    bool,
    bool,
    bool,
);

/// Reads the beacon a datagram holds, by `tcsprotocol::Beacon::read`.
///
/// # Arguments
///
/// * `py`       - The interpreter.
/// * `datagram` - The bytes that arrived on the beacon link.
///
/// # Returns
///
/// What the beacon says, in the order [`Fields`] gives.
///
/// # Errors
///
/// `BeaconError`, in the Rust's words, if the datagram holds no beacon.
#[pyfunction]
fn read<'py>(py: Python<'py>, datagram: &[u8]) -> PyResult<Fields<'py>> {
    let beacon = Beacon::read(datagram)
        .map_err(|why| BeaconError::new_err(why.to_string()))?;
    let version = beacon.version;
    Ok((
        beacon.sequence,
        (version.major, version.minor, version.patch),
        PyBytes::new(py, &beacon.digest.0),
        beacon.restart_flag,
        PyBytes::new(py, &beacon.interface.0),
        PyBytes::new(py, &beacon.links.0),
        beacon.flight_check == FlightCheck::Flight,
        beacon.memory_locked,
        beacon.ask_status,
    ))
}

/// Packs a beacon as tcspecial packs it, by
/// `tcsprotocol::BeaconPacker`.
///
/// # Arguments
///
/// * `py`           - The interpreter.
/// * `sequence`     - Which beacon this is, counted from one.
/// * `version`      - The sender's version: major, minor and patch.
/// * `digest`       - The configuration's digest, thirty-two bytes.
/// * `restart_flag` - Whether the restart flag is set.
/// * `interface`    - The interface's digest, sixteen bytes.
/// * `links`        - The link digest, thirty-two bytes.
/// * `flight`       - Whether the flight check found no test code.
/// * `locked`       - Whether the sender's memory is locked.
/// * `ask_status`   - Whether the ground should send QUERY_STATUS.
///
/// # Returns
///
/// The beacon, at most `BEACON_BYTES` long.
///
/// # Errors
///
/// `ValueError` if a digest is not its length: thirty-two bytes, or
/// sixteen for the interface's.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn to_bytes<'py>(
    py: Python<'py>,
    sequence: u32,
    version: (u8, u8, u8),
    digest: &[u8],
    restart_flag: bool,
    interface: &[u8],
    links: &[u8],
    flight: bool,
    locked: bool,
    ask_status: bool,
) -> PyResult<Bound<'py, PyBytes>> {
    let (major, minor, patch) = version;
    let beacon = Beacon {
        sequence,
        version: ConfigVersion {
            major,
            minor,
            patch,
        },
        digest: ConfigDigest(crate::digest("the digest", digest)?),
        restart_flag,
        flight_check: if flight {
            FlightCheck::Flight
        } else {
            FlightCheck::Test
        },
        memory_locked: locked,
        ask_status,
        links: LinkDigest(crate::digest("the link digest", links)?),
        interface: InterfaceDigest(crate::digest(
            "the interface digest",
            interface,
        )?),
    };
    Ok(PyBytes::new(py, &beacon.to_bytes()))
}

/// Makes `tcsprotocol._rust.beacon`.
///
/// # Arguments
///
/// * `py` - The interpreter.
///
/// # Returns
///
/// The submodule.
///
/// # Errors
///
/// A Python error if anything cannot be added to it.
pub fn module(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    let module = PyModule::new(py, "beacon")?;
    module.add_function(wrap_pyfunction!(read, &module)?)?;
    module.add_function(wrap_pyfunction!(to_bytes, &module)?)?;
    module.add("BeaconError", py.get_type::<BeaconError>())?;
    module.add("BEACON_NAME", BEACON_NAME)?;
    module.add("RESTART_FLAG", RESTART_FLAG)?;
    module.add("NORMAL_FLAG", NORMAL_FLAG)?;
    module.add("FLIGHT_CHECK", FLIGHT_CHECK)?;
    module.add("TEST_CHECK", TEST_CHECK)?;
    module.add("LOCKED_FLAG", LOCKED_FLAG)?;
    module.add("UNLOCKED_FLAG", UNLOCKED_FLAG)?;
    module.add("STATUS_OK_FLAG", STATUS_OK_FLAG)?;
    module.add("ASK_STATUS_FLAG", ASK_STATUS_FLAG)?;
    module.add("BEACON_BYTES", BEACON_BYTES)?;
    Ok(module)
}
