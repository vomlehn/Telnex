//! `tcsprotocol._rust.fixed`: CONNECT, RESTART_ARM and RESTART and their
//! answers, as they go on the link, by `tcsprotocol::Command` and
//! `tcsprotocol::Telemetry`, and the status versions this build reads.
//!
//! A ground station sends CONNECT and reads the fixed answers; a test that
//! stands in for the vehicle reads a CONNECT and answers it. Both halves are
//! here so that each is the Rust's.

use pyo3::prelude::*;
use pyo3::types::PyBytes;

use tcsprotocol::{
    Command, CommandStatus, ConfigDigest, ConfigVersion, ConnectCommand,
    ConnectTelemetry, Telemetry,
};

/// A fixed answer as Python is handed it: which command it answers --
/// `connect`, `restart_arm` or `restart` -- its sequence number, its
/// status's number, and for CONNECT's answer the checksum of the
/// configuration the vehicle runs, its version and the newest sequence
/// number it has taken, `None` for the others.
type Answer<'py> = (
    &'static str,
    u32,
    u8,
    Option<Bound<'py, PyBytes>>,
    Option<(u8, u8, u8)>,
    Option<u32>,
);

/// Takes a configuration's checksum from Python.
///
/// # Arguments
///
/// * `bytes` - The sixteen bytes.
///
/// # Returns
///
/// The checksum.
///
/// # Errors
///
/// `ValueError` if it is not sixteen bytes.
fn checksum(bytes: &[u8]) -> PyResult<ConfigDigest> {
    bytes.try_into().map(ConfigDigest).map_err(|_| {
        pyo3::exceptions::PyValueError::new_err(format!(
            "a configuration's checksum is sixteen bytes, and this is {}",
            bytes.len()
        ))
    })
}

/// A CONNECT, as it goes on the link.
///
/// # Arguments
///
/// * `py`       - The interpreter.
/// * `sequence` - Its sequence number.
/// * `running`  - The checksum of the configuration this station read.
///
/// # Returns
///
/// The datagram.
///
/// # Errors
///
/// `ValueError` if the checksum is not sixteen bytes.
#[pyfunction]
fn connect<'py>(
    py: Python<'py>,
    sequence: u32,
    running: &[u8],
) -> PyResult<Bound<'py, PyBytes>> {
    let command =
        Command::Connect(ConnectCommand::new(sequence, checksum(running)?));
    Ok(PyBytes::new(py, &command.to_bytes()))
}

/// The fixed answer a datagram holds, read as the Rust reads one: exactly
/// its layout's length, and nothing else.
///
/// # Arguments
///
/// * `py`       - The interpreter.
/// * `datagram` - The datagram received.
///
/// # Returns
///
/// The answer, as [`Answer`] gives it, or `None` where the datagram is not
/// exactly one of the three.
#[pyfunction]
fn answer<'py>(py: Python<'py>, datagram: &[u8]) -> Option<Answer<'py>> {
    let read = Telemetry::read(datagram).ok()?;
    let header = read.header();
    let (kind, connect) = match &read {
        Telemetry::Connect(answer) => ("connect", Some(answer)),
        Telemetry::RestartArm(_) => ("restart_arm", None),
        Telemetry::Restart(_) => ("restart", None),
        _ => return None,
    };
    Some((
        kind,
        header.sequence,
        header.status.number(),
        connect.map(|answer| PyBytes::new(py, &answer.digest.0)),
        connect.map(|answer| {
            (
                answer.version.major,
                answer.version.minor,
                answer.version.patch,
            )
        }),
        connect.map(|answer| answer.newest_taken),
    ))
}

/// The CONNECT a datagram holds, for a test that stands in for the vehicle.
///
/// # Arguments
///
/// * `py`       - The interpreter.
/// * `datagram` - The datagram received.
///
/// # Returns
///
/// Its sequence number and the checksum it carries, or `None` where the
/// datagram is not a CONNECT.
#[pyfunction]
fn read_connect<'py>(
    py: Python<'py>,
    datagram: &[u8],
) -> Option<(u32, Bound<'py, PyBytes>)> {
    match Command::read(datagram).ok()? {
        Command::Connect(command) => {
            Some((command.header.sequence, PyBytes::new(py, &command.digest.0)))
        }
        _ => None,
    }
}

/// CONNECT's answer, a success, as the vehicle sends it: for a test that
/// stands in for the vehicle.
///
/// # Arguments
///
/// * `py`           - The interpreter.
/// * `sequence`     - The sequence number of the CONNECT it answers.
/// * `running`      - The checksum of the configuration the vehicle runs.
/// * `version`      - The vehicle's version: major, minor and patch.
/// * `newest_taken` - The newest sequence number it has taken.
///
/// # Returns
///
/// The datagram.
///
/// # Errors
///
/// `ValueError` if the checksum is not sixteen bytes.
#[pyfunction]
fn connect_answer<'py>(
    py: Python<'py>,
    sequence: u32,
    running: &[u8],
    version: (u8, u8, u8),
    newest_taken: u32,
) -> PyResult<Bound<'py, PyBytes>> {
    let (major, minor, patch) = version;
    let answer = Telemetry::Connect(ConnectTelemetry::new(
        sequence,
        ConfigVersion {
            major,
            minor,
            patch,
        },
        checksum(running)?,
        newest_taken,
    ));
    Ok(PyBytes::new(py, &answer.to_bytes()))
}

/// Makes `tcsprotocol._rust.fixed`.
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
    let module = PyModule::new(py, "fixed")?;
    module.add_function(wrap_pyfunction!(connect, &module)?)?;
    module.add_function(wrap_pyfunction!(answer, &module)?)?;
    module.add_function(wrap_pyfunction!(read_connect, &module)?)?;
    module.add_function(wrap_pyfunction!(connect_answer, &module)?)?;
    module.add("SUCCESS", CommandStatus::Success.number())?;
    // The layouts of QUERY_STATUS's answer this build reads, by the number
    // QUERY_STATUS_VERSION answers with: a station reads the status only
    // where the vehicle's is among them.
    module.add(
        "STATUS_VERSIONS",
        tcsprotocol::status_version::StatusVersion::ALL
            .iter()
            .map(|version| *version as u16)
            .collect::<Vec<u16>>(),
    )?;
    Ok(module)
}
