//! `tcsprotocol._rust.form`: what a node sends the ground -- a value in a
//! unit, a decision, a whole number, or bytes -- as
//! `tcsprotocol::graph::fprime::Form` says it, with `tcsprotocol::unit`'s
//! table of units behind it, for `python/tcsprotocol/form.py`.
//!
//! A unit crosses as its Rust name, `Kelvin`, which names it where a symbol
//! cannot.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use tcsprotocol::graph::fprime::Form;
use tcsprotocol::graph::{link_types, telemetry, Graph};
use tcsprotocol::link_type::{Basic, LinkType};
use tcsprotocol::node::vehicle::compute;
use tcsprotocol::unit::Unit;

/// A unit as Python is handed it: its Rust name, its symbol, what it is
/// called in a sentence, how many counts are in one of it, and its value
/// type's name.
type UnitRow = (String, &'static str, &'static str, f64, &'static str);

/// A unit's Rust name.
///
/// # Arguments
///
/// * `unit` - The unit.
///
/// # Returns
///
/// Its name: `Kelvin`, `MetrePerSecond`.
fn variant(unit: Unit) -> String {
    format!("{unit:?}")
}

/// Every unit, in the table's order: `Unit::ALL`.
///
/// # Returns
///
/// Each as [`UnitRow`] gives it.
#[pyfunction]
fn units() -> Vec<UnitRow> {
    Unit::ALL
        .iter()
        .map(|&unit| {
            (
                variant(unit),
                unit.symbol(),
                unit.name(),
                unit.per_unit(),
                unit.type_name(),
            )
        })
        .collect()
}

/// The unit a file writes: `Unit::of`.
///
/// # Arguments
///
/// * `said` - The unit as written: `K`, `m/s`.
///
/// # Returns
///
/// Its Rust name.
///
/// # Errors
///
/// `ValueError`, listing every unit, for one that is none of them.
#[pyfunction]
fn unit_of(said: &str) -> PyResult<String> {
    Unit::of(said).map(variant).map_err(PyValueError::new_err)
}

/// The unit of a value type a configuration names: `Unit::of_type_name`.
///
/// # Arguments
///
/// * `said` - The type's name: `kelvin`, `metre_per_second`.
///
/// # Returns
///
/// Its unit's Rust name, or `None` for a name that is no value type.
#[pyfunction]
fn unit_of_type_name(said: &str) -> Option<String> {
    Unit::of_type_name(said.trim()).map(variant)
}

/// What a node sends the ground: `Form::of`, of the configuration read by
/// `Graph::load`, for a node among `telemetry::sources`, and bytes for any
/// other.
///
/// # Arguments
///
/// * `config` - The configuration's path.
/// * `source` - The node's name.
///
/// # Returns
///
/// The form's kind -- `Datum`, `Value`, `Decision`, `Whole`, `Float`,
/// `String` or `Structure` -- the value's unit, by its Rust name, or
/// `None`, and the whole number's or the float's type, `u8` to `i64`, `f32`
/// or `f64`; for a string or a structure, what it holds as the Rust's
/// `Debug` writes it, `Some(16)` or `[("x", I16)]`, so that the Python says
/// it as the Rust does without stating how; or `None`.
///
/// # Errors
///
/// `ValueError`, naming the file, for a configuration that does not read,
/// or a node whose `world-out` carries a type that does not.
#[pyfunction]
fn form_of(
    config: &str,
    source: &str,
) -> PyResult<(&'static str, Option<String>, Option<String>)> {
    let graph = Graph::load(config)
        .map_err(|why| PyValueError::new_err(why.to_string()))?;
    // What the node's world-out carries is asked first, so that a type
    // that does not read is refused, in the Rust's words, rather than
    // taken for bytes: what a node sends is not guessed at.
    if let Some(node) = graph.node(source) {
        link_types::carries(node, "world-out").map_err(|why| {
            PyValueError::new_err(format!("{config}: \"{source}\": {why}"))
        })?;
    }
    // A node that does not reach the ground sends it nothing, so what it
    // sends is bytes to the ground, whatever it carries aboard.
    if !telemetry::sources(&graph).contains(source) {
        return Ok(("Datum", None, None));
    }
    Ok(match Form::of(&graph, source) {
        Form::Datum => ("Datum", None, None),
        Form::Value(unit) => ("Value", Some(variant(unit)), None),
        Form::Decision => ("Decision", None, None),
        Form::Whole(basic) => ("Whole", None, Some(basic.name().to_string())),
        Form::Float(basic) => ("Float", None, Some(basic.name().to_string())),
        Form::String(most) => ("String", None, Some(format!("{most:?}"))),
        Form::Structure(fields) => {
            ("Structure", None, Some(format!("{fields:?}")))
        }
    })
}

/// Whether a type is sent the ground after a count of its bytes:
/// `LinkType::is_counted`.
///
/// # Arguments
///
/// * `said` - The type's name.
///
/// # Returns
///
/// Whether it is; `False` for a name that is no type, such as a
/// structure's.
#[pyfunction]
fn is_counted(said: &str) -> bool {
    LinkType::of(said).is_ok_and(|kind| kind.is_counted())
}

/// Whether a type is a whole number, `u8` to `i64`: `Basic::is_whole`.
///
/// # Arguments
///
/// * `said` - The type's name.
///
/// # Returns
///
/// Whether it is.
#[pyfunction]
fn is_whole(said: &str) -> bool {
    Basic::of(said).is_some_and(Basic::is_whole)
}

/// Makes `tcsprotocol._rust.form`.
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
    let module = PyModule::new(py, "form")?;
    for function in [
        wrap_pyfunction!(units, &module)?,
        wrap_pyfunction!(unit_of, &module)?,
        wrap_pyfunction!(unit_of_type_name, &module)?,
        wrap_pyfunction!(form_of, &module)?,
        wrap_pyfunction!(is_counted, &module)?,
        wrap_pyfunction!(is_whole, &module)?,
    ] {
        module.add_function(function)?;
    }
    module.add("VALUE_BYTES", compute::VALUE_BYTES)?;
    module.add("DECISION_ON", compute::DECISION_ON)?;
    module.add("DECISION_OFF", compute::DECISION_OFF)?;
    Ok(module)
}
