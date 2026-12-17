//! `tcsprotocol._rust.watch`: a ground station's watch on the beacon link,
//! as `tcsmoc::beacon` keeps it, for `python/tcsmoc/beacon.py`.
//!
//! [`Schedule`] is the stages the last beacon ages through, and [`Hearing`]
//! what a station has heard: the Python reads its own socket and hands each
//! datagram to a `Hearing`, with the time from its own clock, so that a
//! test can give the time. A time crosses as nanoseconds since the UNIX
//! epoch, a length of time as nanoseconds, and a step or a stage that
//! never ends as `None`; a stage as its label in lower case, `heard`; a
//! digest as thirty-two bytes.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use tcsmoc::beacon::{
    self, Arrived, Blink, Contact, Pass, Schedule as Stages, Showing, Stage,
    Step,
};
use tcsprotocol::graph::link_table::LinkDigest;
use tcsprotocol::{BeaconLink, ConfigDigest, HostPort};

use crate::time::{duration, nanoseconds};

/// A step as Python is handed it: how long it holds, `None` for ever; its
/// stage; and its blink, on and off, or `None` where it is steady.
type StepTuple = (Option<u128>, &'static str, Option<(u128, u128)>);

/// A step as Python gives it: as [`StepTuple`], the stage's name its own.
type GivenStep = (Option<u128>, String, Option<(u128, u128)>);

/// What to show as Python is handed it: the stage, whether an indicator is
/// lit, and how long until that changes by itself, or `None`.
type ShowingTuple = (&'static str, bool, Option<u128>);

/// A pass as Python is handed it: what arrived -- `beacon`, `nothing` or
/// `broken` -- what to show, when the last beacon arrived, what it said,
/// the contact -- `made` or `lost` -- and the remarks and warnings.
type PassTuple = (
    &'static str,
    ShowingTuple,
    Option<u128>,
    String,
    &'static str,
    Vec<String>,
    Vec<String>,
);

/// A stage, as Python names it.
///
/// # Arguments
///
/// * `stage` - The stage.
///
/// # Returns
///
/// Its name.
fn stage_name(stage: Stage) -> &'static str {
    match stage {
        Stage::Unheard => "unheard",
        Stage::Heard => "heard",
        Stage::Aging => "aging",
        Stage::Waiting => "waiting",
    }
}

/// A stage Python named.
///
/// # Arguments
///
/// * `name` - Its name.
///
/// # Returns
///
/// The stage.
///
/// # Errors
///
/// `ValueError` for a name no stage has.
fn stage_of(name: &str) -> PyResult<Stage> {
    match name {
        "unheard" => Ok(Stage::Unheard),
        "heard" => Ok(Stage::Heard),
        "aging" => Ok(Stage::Aging),
        "waiting" => Ok(Stage::Waiting),
        other => Err(PyValueError::new_err(format!(
            "\"{other}\" is no stage: unheard, heard, aging or waiting"
        ))),
    }
}

/// A length of time from Python, `None` being for ever.
///
/// # Arguments
///
/// * `nanos` - The length in nanoseconds, or `None`.
///
/// # Returns
///
/// The length, `Duration::MAX` for ever.
fn length(nanos: Option<u128>) -> Duration {
    nanos.map_or(Duration::MAX, |nanos| {
        let seconds = u64::try_from(nanos / 1_000_000_000).unwrap_or(u64::MAX);
        Duration::new(seconds, (nanos % 1_000_000_000) as u32)
    })
}

/// A length of time for Python, for ever being `None`.
///
/// # Arguments
///
/// * `length` - The length.
///
/// # Returns
///
/// It in nanoseconds, or `None` for `Duration::MAX`.
fn nanos(length: Duration) -> Option<u128> {
    (length != Duration::MAX).then_some(length.as_nanos())
}

/// A time from Python.
///
/// # Arguments
///
/// * `at` - Nanoseconds since the UNIX epoch.
///
/// # Returns
///
/// The time.
///
/// # Errors
///
/// `ValueError` for a time too late to hold.
fn time(at: u128) -> PyResult<SystemTime> {
    Ok(UNIX_EPOCH + duration(at)?)
}

/// A time for Python.
///
/// # Arguments
///
/// * `at` - The time.
///
/// # Returns
///
/// Nanoseconds since the UNIX epoch; nought for one before it.
fn since_epoch(at: SystemTime) -> u128 {
    at.duration_since(UNIX_EPOCH).map_or(0, nanoseconds)
}

/// What to show, for Python.
///
/// # Arguments
///
/// * `showing` - What to show.
///
/// # Returns
///
/// It, as [`ShowingTuple`] gives it.
fn showing(showing: Showing) -> ShowingTuple {
    (
        stage_name(showing.stage),
        showing.lit,
        showing.until.map(|until| until.as_nanos()),
    )
}

/// A contact, for Python.
///
/// # Arguments
///
/// * `contact` - The contact.
///
/// # Returns
///
/// `made` or `lost`.
fn contact(contact: Contact) -> &'static str {
    match contact {
        Contact::Made => "made",
        Contact::Lost => "lost",
    }
}

/// A pass, for Python.
///
/// # Arguments
///
/// * `pass` - The pass.
///
/// # Returns
///
/// It, as [`PassTuple`] gives it.
fn pass(pass: &Pass) -> PassTuple {
    (
        match pass.arrived {
            Arrived::Beacon => "beacon",
            Arrived::Nothing => "nothing",
            Arrived::Broken => "broken",
        },
        showing(pass.showing),
        pass.at.map(since_epoch),
        pass.said.clone(),
        contact(pass.contact),
        pass.remarks.clone(),
        pass.warnings.clone(),
    )
}

/// The stages the last beacon's age passes through: `tcsmoc::beacon`'s
/// `Schedule`.
#[pyclass(frozen)]
struct Schedule {
    /// The Rust's schedule.
    stages: Stages,
}

#[pymethods]
impl Schedule {
    /// A schedule of the steps given.
    ///
    /// # Arguments
    ///
    /// * `steps` - Each as [`StepTuple`] gives it, the stage by name.
    ///
    /// # Returns
    ///
    /// The schedule.
    ///
    /// # Errors
    ///
    /// `ValueError` for a stage no stage has.
    #[new]
    fn new(steps: Vec<GivenStep>) -> PyResult<Self> {
        let steps = steps
            .into_iter()
            .map(|(holds, stage, blink)| {
                Ok(Step {
                    holds: length(holds),
                    stage: stage_of(&stage)?,
                    blink: blink.map(|(on, off)| Blink {
                        on: length(Some(on)),
                        off: length(Some(off)),
                    }),
                })
            })
            .collect::<PyResult<Vec<Step>>>()?;
        Ok(Schedule {
            stages: Stages::of(steps),
        })
    }

    /// What tcs-moc shows for a vehicle that beacons every `interval`:
    /// `Schedule::for_interval`.
    ///
    /// # Arguments
    ///
    /// * `interval` - How often it beacons, in nanoseconds; nought for the
    ///                standard interval.
    ///
    /// # Returns
    ///
    /// The schedule.
    #[staticmethod]
    fn for_interval(interval: u128) -> Self {
        Schedule {
            stages: Stages::for_interval(length(Some(interval))),
        }
    }

    /// The steps, for a window that colours them.
    ///
    /// # Returns
    ///
    /// Each as [`StepTuple`] gives it.
    fn steps(&self) -> Vec<StepTuple> {
        self.stages
            .steps()
            .iter()
            .map(|step| {
                (
                    nanos(step.holds),
                    stage_name(step.stage),
                    step.blink.map(|blink| {
                        (blink.on.as_nanos(), blink.off.as_nanos())
                    }),
                )
            })
            .collect()
    }

    /// How long contact is held after a beacon.
    ///
    /// # Returns
    ///
    /// It in nanoseconds, or `None` for ever.
    fn while_in_contact(&self) -> Option<u128> {
        nanos(self.stages.while_in_contact())
    }

    /// What to show for a beacon `elapsed` nanoseconds old.
    ///
    /// # Arguments
    ///
    /// * `elapsed` - Its age, in nanoseconds.
    ///
    /// # Returns
    ///
    /// What to show.
    fn at(&self, elapsed: u128) -> ShowingTuple {
        showing(self.stages.at(length(Some(elapsed))))
    }

    /// What to show, given when the last beacon arrived and the time now.
    ///
    /// # Arguments
    ///
    /// * `last` - When it arrived, or `None` where none has.
    /// * `now`  - The time now.
    ///
    /// # Returns
    ///
    /// What to show.
    ///
    /// # Errors
    ///
    /// `ValueError` for a time too late to hold.
    fn after(&self, last: Option<u128>, now: u128) -> PyResult<ShowingTuple> {
        let last = last.map(time).transpose()?;
        Ok(showing(self.stages.after(last, time(now)?)))
    }

    /// Whether the spacecraft is being heard from, for a beacon this old.
    ///
    /// # Arguments
    ///
    /// * `elapsed` - Its age, in nanoseconds.
    ///
    /// # Returns
    ///
    /// `made` or `lost`.
    fn contact(&self, elapsed: u128) -> &'static str {
        contact(self.stages.contact(length(Some(elapsed))))
    }

    /// Whether the spacecraft is being heard from, now.
    ///
    /// # Arguments
    ///
    /// * `last` - When the last beacon arrived, or `None` where none has.
    /// * `now`  - The time now.
    ///
    /// # Returns
    ///
    /// `made` or `lost`.
    ///
    /// # Errors
    ///
    /// `ValueError` for a time too late to hold.
    fn contact_at(
        &self,
        last: Option<u128>,
        now: u128,
    ) -> PyResult<&'static str> {
        let last = last.map(time).transpose()?;
        Ok(contact(self.stages.contact_at(last, time(now)?)))
    }
}

/// What a ground station has heard on its beacon link: `tcsmoc::beacon`'s
/// `Hearing`. Changed by every datagram, so neither frozen nor shared: a
/// Python station holds one and hands it each datagram in turn.
#[pyclass]
struct Hearing {
    /// The Rust's hearing.
    hearing: beacon::Hearing,
}

#[pymethods]
impl Hearing {
    /// Hears nothing yet.
    ///
    /// # Arguments
    ///
    /// * `send`     - Where beacons come from: its host and its port.
    /// * `recv`     - Where they are received.
    /// * `schedule` - The stages the last beacon ages through.
    /// * `expected` - This station's configuration digest, which each
    ///                beacon's is compared with; `None` to compare nothing.
    /// * `links`    - This station's link digest, likewise.
    /// * `flying`   - Whether a beacon saying `test` is a mismatch.
    ///
    /// # Returns
    ///
    /// The hearing.
    ///
    /// # Errors
    ///
    /// `ValueError` for a digest that is not thirty-two bytes.
    #[new]
    #[pyo3(signature = (send, recv, schedule, expected=None, links=None, flying=false))]
    fn new(
        send: (String, u16),
        recv: (String, u16),
        schedule: &Schedule,
        expected: Option<&[u8]>,
        links: Option<&[u8]>,
        flying: bool,
    ) -> PyResult<Self> {
        let at = |(address, port): (String, u16)| HostPort { address, port };
        let expected = expected
            .map(|bytes| {
                crate::digest("this station's digest", bytes).map(ConfigDigest)
            })
            .transpose()?;
        let mut hearing = beacon::Hearing::new(
            BeaconLink {
                send: at(send),
                recv: at(recv),
            },
            schedule.stages.clone(),
            expected,
        );
        if let Some(links) = links {
            hearing = hearing.with_links(LinkDigest(crate::digest(
                "this station's links",
                links,
            )?));
        }
        if flying {
            hearing = hearing.flying();
        }
        Ok(Hearing { hearing })
    }

    /// Starts a pass: what the last one remarked and warned of is not this
    /// one's.
    fn begin(&mut self) {
        self.hearing.begin();
    }

    /// What is shown now, and how long until it changes by itself.
    ///
    /// # Arguments
    ///
    /// * `now` - The time now.
    ///
    /// # Returns
    ///
    /// What to show.
    ///
    /// # Errors
    ///
    /// `ValueError` for a time too late to hold.
    fn waiting(&self, now: u128) -> PyResult<ShowingTuple> {
        Ok(showing(self.hearing.waiting(time(now)?)))
    }

    /// Folds in one datagram.
    ///
    /// # Arguments
    ///
    /// * `datagram` - What arrived.
    /// * `sender`   - Where it came from: its IP address, as text, and its
    ///                port.
    /// * `now`      - When it arrived.
    ///
    /// # Returns
    ///
    /// The pass it makes. A sender whose address is not an IP address is a
    /// stranger's, as a datagram from anywhere beacons do not come from.
    ///
    /// # Errors
    ///
    /// `ValueError` for a time too late to hold.
    fn heard(
        &mut self,
        datagram: &[u8],
        sender: (String, u16),
        now: u128,
    ) -> PyResult<PassTuple> {
        let ip = sender
            .0
            .parse::<IpAddr>()
            .unwrap_or(IpAddr::from([0, 0, 0, 0]));
        let from = SocketAddr::new(ip, sender.1);
        Ok(pass(self.hearing.heard(datagram, from, time(now)?)))
    }

    /// Folds in a pass that found nothing, or whose socket broke.
    ///
    /// # Arguments
    ///
    /// * `broken` - Whether the socket broke.
    /// * `now`    - The time now.
    ///
    /// # Returns
    ///
    /// The pass.
    ///
    /// # Errors
    ///
    /// `ValueError` for a time too late to hold.
    fn nothing(&mut self, broken: bool, now: u128) -> PyResult<PassTuple> {
        let arrived = if broken {
            Arrived::Broken
        } else {
            Arrived::Nothing
        };
        Ok(pass(self.hearing.after(arrived, time(now)?)))
    }
}

/// What a beacon said, as a window shows it: `beacon::message_of`.
///
/// # Arguments
///
/// * `datagram` - The bytes that arrived on the beacon link.
///
/// # Returns
///
/// The line.
#[pyfunction]
fn message_of(datagram: &[u8]) -> String {
    beacon::message_of(datagram)
}

/// When a beacon arrived, as a window shows it: `beacon::received_at`.
///
/// # Arguments
///
/// * `at` - When, or `None` where none has.
///
/// # Returns
///
/// The time of day, or the placeholder.
///
/// # Errors
///
/// `ValueError` for a time too late to hold.
#[pyfunction]
fn received_at(at: Option<u128>) -> PyResult<String> {
    Ok(beacon::received_at(at.map(time).transpose()?))
}

/// How many beacons have gone missing since the last one arrived:
/// `beacon::missed`.
///
/// # Arguments
///
/// * `elapsed`  - How long ago it arrived, in nanoseconds.
/// * `interval` - How often the vehicle beacons, in nanoseconds.
///
/// # Returns
///
/// One for each interval passed in full; nought for an interval of nought.
#[pyfunction]
fn missed(elapsed: u128, interval: u128) -> u128 {
    beacon::missed(length(Some(elapsed)), length(Some(interval)))
}

/// What a stage is called where a person reads it: `Stage::label`.
///
/// # Arguments
///
/// * `stage` - The stage, by name.
///
/// # Returns
///
/// Its label.
///
/// # Errors
///
/// `ValueError` for a name no stage has.
#[pyfunction]
fn label(stage: &str) -> PyResult<&'static str> {
    Ok(stage_of(stage)?.label())
}

/// What one CONNECT heard back, as a station says it:
/// `tcsmoc::listening::Heard::said`.
///
/// # Arguments
///
/// * `ours`    - This station's checksum, thirty-two bytes.
/// * `matched` - Whether the vehicle answered with it.
/// * `running` - The checksum the vehicle answered with, or `None` where no
///               answer came.
/// * `version` - The vehicle's build, `major.minor.patch`, or `None`.
///
/// # Returns
///
/// The sentence.
///
/// # Errors
///
/// `ValueError` for a checksum that is not thirty-two bytes.
#[pyfunction]
#[pyo3(signature = (ours, matched, running=None, version=None))]
fn connect_said(
    ours: &[u8],
    matched: bool,
    running: Option<&[u8]>,
    version: Option<&str>,
) -> PyResult<String> {
    use tcsmoc::listening::Heard;
    let ours = ConfigDigest(crate::digest("this station's checksum", ours)?);
    let heard = match (matched, running) {
        (true, _) => Heard::Matched(
            version
                .and_then(tcsprotocol::ConfigVersion::of_text)
                .unwrap_or(tcsprotocol::ConfigVersion {
                    major: 0,
                    minor: 0,
                    patch: 0,
                }),
        ),
        (false, Some(running)) => Heard::Other(ConfigDigest(crate::digest(
            "the vehicle's checksum",
            running,
        )?)),
        (false, None) => Heard::Nothing("none came in time".to_string()),
    };
    Ok(heard.said(ours))
}

/// The colour an indicator shows for a stage of staleness:
/// `beacon::Lamp::of`.
///
/// # Arguments
///
/// * `stage` - The stage, by name.
/// * `lit`   - Whether the indicator is lit, or in the dark half of a
///             blink.
/// * `heard` - Whether a beacon has ever arrived.
///
/// # Returns
///
/// The colour, as `#rrggbb`.
///
/// # Errors
///
/// `ValueError` for a name no stage has.
#[pyfunction]
fn lamp(stage: &str, lit: bool, heard: bool) -> PyResult<String> {
    let showing = Showing {
        stage: stage_of(stage)?,
        lit,
        until: None,
    };
    let (red, green, blue) = beacon::Lamp::of(&showing, heard).rgb();
    Ok(format!("#{red:02x}{green:02x}{blue:02x}"))
}

/// Every lamp's colour, by name, for a panel that draws them.
///
/// # Returns
///
/// `unknown`, `off`, `well`, `watch` and `wrong`, each as `#rrggbb`.
#[pyfunction]
fn lamps() -> Vec<(&'static str, String)> {
    use beacon::Lamp;
    [
        ("unknown", Lamp::Unknown),
        ("off", Lamp::Off),
        ("well", Lamp::Well),
        ("watch", Lamp::Watch),
        ("wrong", Lamp::Wrong),
    ]
    .map(|(name, lamp)| {
        let (red, green, blue) = lamp.rgb();
        (name, format!("#{red:02x}{green:02x}{blue:02x}"))
    })
    .to_vec()
}

/// Makes `tcsprotocol._rust.watch`.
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
    let module = PyModule::new(py, "watch")?;
    module.add_class::<Schedule>()?;
    module.add_class::<Hearing>()?;
    module.add_function(wrap_pyfunction!(message_of, &module)?)?;
    module.add_function(wrap_pyfunction!(received_at, &module)?)?;
    module.add_function(wrap_pyfunction!(missed, &module)?)?;
    module.add_function(wrap_pyfunction!(label, &module)?)?;
    module.add_function(wrap_pyfunction!(connect_said, &module)?)?;
    module.add_function(wrap_pyfunction!(lamp, &module)?)?;
    module.add_function(wrap_pyfunction!(lamps, &module)?)?;
    module.add("STANDARD_INTERVAL", beacon::STANDARD_INTERVAL.as_nanos())?;
    module.add("BLINKING_AFTER_MISSED", beacon::BLINKING_AFTER_MISSED)?;
    module.add("AGING_AFTER_MISSED", beacon::AGING_AFTER_MISSED)?;
    module.add("WAITING_AFTER_MISSED", beacon::WAITING_AFTER_MISSED)?;
    module.add("NO_BEACON_MESSAGE", beacon::NO_BEACON_MESSAGE)?;
    module.add("NO_TRANSFER_TIME", tcsprotocol::NO_TRANSFER_TIME)?;
    module.add("AGREES_AGAIN", beacon::AGREES_AGAIN)?;
    Ok(module)
}
