//! `tcsprotocol._rust.simulation`: what a run simulates, as
//! `tcsprotocol::simulate` reads it and `tcsmoc::simulation` holds the
//! ground to it; and whether the simulator is ready for the run, as
//! `tcsprotocol::ready` says it on tcs-sim's readiness socket and
//! `tcsmoc::simulator` waits for it.
//!
//! A mode crosses as its name, `none`, `some` or `all`; a digest as
//! thirty-two bytes; a length of time as seconds.

use std::net::{SocketAddr, ToSocketAddrs};
use std::time::Duration;

use pyo3::create_exception;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBytes;

use tcsprotocol::ready::{
    Answer, Reason, Request, SetUpFor, State, ANSWER_BYTES, REQUEST_BYTES,
};
use tcsprotocol::simulate::{self, Mode, SIM_PATH_VAR};
use tcsprotocol::ConfigDigest;

create_exception!(
    tcsmoc.simulator,
    NotReady,
    pyo3::exceptions::PyException,
    "What waiting came to, where it was not a simulator ready for this \
     run. Its second argument is the kind: silent, starting, failed, \
     differs or socket."
);

/// A run set up for, as Python is handed it: the configuration's digest,
/// the simulator file's, and the mode.
type SetUp<'py> = (Bound<'py, PyBytes>, Bound<'py, PyBytes>, &'static str);

/// A mode Python named.
///
/// # Arguments
///
/// * `name` - Its name.
///
/// # Returns
///
/// The mode.
///
/// # Errors
///
/// `ValueError` for a name no mode has.
fn mode(name: &str) -> PyResult<Mode> {
    Mode::from_name(name).ok_or_else(|| {
        PyValueError::new_err(format!(
            "\"{name}\" is no simulation mode: none, some or all"
        ))
    })
}

/// A run set up for, from Python.
///
/// # Arguments
///
/// * `configuration` - The configuration's digest.
/// * `simulator`     - The simulator file's.
/// * `mode`          - The mode, by name.
///
/// # Returns
///
/// It.
///
/// # Errors
///
/// `ValueError` for a digest or a mode that is not one.
fn set_up(
    configuration: &[u8],
    simulator: &[u8],
    mode: &str,
) -> PyResult<SetUpFor> {
    Ok(SetUpFor {
        configuration: ConfigDigest(crate::digest(
            "the configuration's digest",
            configuration,
        )?),
        simulator: ConfigDigest(crate::digest(
            "the simulator file's digest",
            simulator,
        )?),
        mode: self::mode(mode)?,
    })
}

/// The simulator file beside a configuration and named for it:
/// `config::sim_path_beside`.
///
/// # Arguments
///
/// * `config` - The configuration's path.
///
/// # Returns
///
/// The file's path, or `None` where there is none.
#[pyfunction]
fn sim_path_beside(config: &str) -> Option<String> {
    tcsprotocol::config::sim_path_beside(config)
}

/// The mode a simulator file states: `simulate::mode_of`.
///
/// # Arguments
///
/// * `sim` - The simulator file's path.
///
/// # Returns
///
/// `none`, `some` or `all`; `none` where it states none.
///
/// # Errors
///
/// `ValueError` where the file cannot be read, so the mode cannot be known.
#[pyfunction]
fn mode_of(sim: &str) -> PyResult<&'static str> {
    simulate::mode_of(sim)
        .map(Mode::name)
        .map_err(PyValueError::new_err)
}

/// How a mode is stated, for a message: `simulate::stated`.
///
/// # Arguments
///
/// * `mode` - The mode, by name.
///
/// # Returns
///
/// The words, as `simulate: all`.
///
/// # Errors
///
/// `ValueError` for a name no mode has.
#[pyfunction]
fn stated(mode: &str) -> PyResult<String> {
    Ok(simulate::stated(self::mode(mode)?))
}

/// Allows a simulation feature of the ground's in a run, or refuses it:
/// `tcsmoc::simulation::allow`.
///
/// # Arguments
///
/// * `feature` - What the feature is, as its user asked for it.
/// * `mode`    - The run's mode, by name.
/// * `sim`     - The simulator file that states it, or `None`.
///
/// # Errors
///
/// `ValueError` under the flight setting, saying what to change.
#[pyfunction]
#[pyo3(signature = (feature, mode, sim=None))]
fn allow(feature: &str, mode: &str, sim: Option<&str>) -> PyResult<()> {
    tcsmoc::simulation::allow(feature, self::mode(mode)?, sim)
        .map_err(PyValueError::new_err)
}

/// A readiness request, as a harness sends it: `ready::Request`.
///
/// # Arguments
///
/// * `py`       - The interpreter.
/// * `sequence` - Its sequence number.
///
/// # Returns
///
/// The datagram.
#[pyfunction]
fn request(py: Python<'_>, sequence: u32) -> Bound<'_, PyBytes> {
    PyBytes::new(py, &Request { sequence }.encode())
}

/// The sequence number of a readiness request, for a test that stands in
/// for tcs-sim: `Request::decode`.
///
/// # Arguments
///
/// * `data` - The datagram.
///
/// # Returns
///
/// Its sequence number, or `None` where it is not a request.
#[pyfunction]
fn read_request(data: &[u8]) -> Option<u32> {
    Request::decode(data).map(|request| request.sequence)
}

/// A readiness answer, as tcs-sim sends it: `Answer::encode`.
///
/// # Arguments
///
/// * `py`            - The interpreter.
/// * `sequence`      - The sequence number it answers.
/// * `state`         - `starting`, `ready` or `failed`.
/// * `configuration` - The configuration's digest it is set up for.
/// * `simulator`     - The simulator file's.
/// * `mode`          - The mode, by name.
/// * `reason`        - Why it failed, or nothing.
///
/// # Returns
///
/// The datagram.
///
/// # Errors
///
/// `ValueError` for a state, digest or mode that is not one.
#[pyfunction]
fn answer<'py>(
    py: Python<'py>,
    sequence: u32,
    state: &str,
    configuration: &[u8],
    simulator: &[u8],
    mode: &str,
    reason: &str,
) -> PyResult<Bound<'py, PyBytes>> {
    let state = match state {
        "starting" => State::Starting,
        "ready" => State::Ready,
        "failed" => State::Failed,
        other => {
            return Err(PyValueError::new_err(format!(
                "\"{other}\" is no state: starting, ready or failed"
            )))
        }
    };
    let mut out = [0u8; ANSWER_BYTES];
    Answer {
        sequence,
        state,
        set_up_for: set_up(configuration, simulator, mode)?,
        reason: Reason::of(reason),
    }
    .encode(&mut out);
    Ok(PyBytes::new(py, &out))
}

/// What a readiness answer says: `Answer::decode`.
///
/// # Arguments
///
/// * `py`   - The interpreter.
/// * `data` - The datagram.
///
/// # Returns
///
/// Its sequence number, its state, what it is set up for and its reason,
/// or `None` where it is not an answer.
#[pyfunction]
fn read_answer<'py>(
    py: Python<'py>,
    data: &[u8],
) -> Option<(u32, &'static str, SetUp<'py>, String)> {
    let answer = Answer::decode(data)?;
    let set_up = &answer.set_up_for;
    Some((
        answer.sequence,
        answer.state.name(),
        (
            PyBytes::new(py, &set_up.configuration.0),
            PyBytes::new(py, &set_up.simulator.0),
            set_up.mode.name(),
        ),
        answer.reason.as_str().to_string(),
    ))
}

/// How a simulator set up for `theirs` differs from this run, `ours`:
/// `SetUpFor::differences`.
///
/// # Arguments
///
/// * `ours`   - This run: the configuration's digest, the simulator file's
///              and the mode.
/// * `theirs` - What the simulator is set up for, likewise.
///
/// # Returns
///
/// Each difference, with what each side has.
///
/// # Errors
///
/// `ValueError` for a digest or a mode that is not one.
#[pyfunction]
fn differences(
    ours: (Vec<u8>, Vec<u8>, String),
    theirs: (Vec<u8>, Vec<u8>, String),
) -> PyResult<Vec<String>> {
    let ours = set_up(&ours.0, &ours.1, &ours.2)?;
    let theirs = set_up(&theirs.0, &theirs.1, &theirs.2)?;
    Ok(ours.differences(&theirs))
}

/// Waits for the simulator at `at` to be ready for this run:
/// `tcsmoc::simulator::wait`.
///
/// # Arguments
///
/// * `py`            - The interpreter, let go of while waiting.
/// * `at`            - The simulator's host and port.
/// * `configuration` - This run's configuration's digest.
/// * `simulator`     - Its simulator file's.
/// * `mode`          - Its mode, by name.
/// * `patience`      - How long to wait, in seconds.
///
/// # Errors
///
/// `NotReady`, with its kind, where the simulator is not ready for this
/// run; `ValueError` for an address, digest or mode that is not one.
#[pyfunction]
fn wait(
    py: Python<'_>,
    at: (String, u16),
    configuration: &[u8],
    simulator: &[u8],
    mode: &str,
    patience: f64,
) -> PyResult<()> {
    let ours = set_up(configuration, simulator, mode)?;
    let address: SocketAddr = (at.0.as_str(), at.1)
        .to_socket_addrs()
        .ok()
        .and_then(|mut all| all.next())
        .ok_or_else(|| {
            PyValueError::new_err(format!(
                "{}:{} is not an address the simulator can be asked at",
                at.0, at.1
            ))
        })?;
    let patience =
        Duration::try_from_secs_f64(patience.max(0.0)).unwrap_or(Duration::MAX);
    let waited =
        py.detach(|| tcsmoc::simulator::wait(address, &ours, patience));
    waited.map_err(|why| {
        use tcsmoc::simulator::NotReady as N;
        let kind = match why {
            N::Silent { .. } => "silent",
            N::StillStarting { .. } => "starting",
            N::Failed { .. } => "failed",
            N::Differs { .. } => "differs",
            N::Socket { .. } => "socket",
        };
        NotReady::new_err((why.to_string(), kind))
    })
}

/// Makes `tcsprotocol._rust.simulation`.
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
    let module = PyModule::new(py, "simulation")?;
    for function in [
        wrap_pyfunction!(sim_path_beside, &module)?,
        wrap_pyfunction!(mode_of, &module)?,
        wrap_pyfunction!(stated, &module)?,
        wrap_pyfunction!(allow, &module)?,
        wrap_pyfunction!(request, &module)?,
        wrap_pyfunction!(read_request, &module)?,
        wrap_pyfunction!(answer, &module)?,
        wrap_pyfunction!(read_answer, &module)?,
        wrap_pyfunction!(differences, &module)?,
        wrap_pyfunction!(wait, &module)?,
    ] {
        module.add_function(function)?;
    }
    module.add("NotReady", py.get_type::<NotReady>())?;
    module.add("SIM_PATH_VAR", SIM_PATH_VAR)?;
    module.add(
        "MODES",
        [Mode::None, Mode::Some, Mode::All].map(Mode::name).to_vec(),
    )?;
    module.add("FLIGHT", Mode::None.name())?;
    module.add("REQUEST_BYTES", REQUEST_BYTES)?;
    module.add("ANSWER_BYTES", ANSWER_BYTES)?;
    Ok(module)
}
