//! The evdev endpoint: a hand controller's absolute axes, read as they
//! stand.
//!
//! Experimental: run against an event device made through `uinput` by
//! `tests/kernel-dummies.rs`, and against tcs-sim at a `sim_address` by
//! `tests/simulated-devices.rs`; see "What Is Supported and What Is
//! Experimental" in `docs/tcspecial-design.rst`.
//!
//! A reading is each axis the node names, read with `EVIOCGABS` and passed
//! on as a signed 32-bit number, most significant byte first, in the order
//! of its `axes`. The events the device queues are never read: a reading is
//! a sample, which cannot fall behind the stick, and the kernel drops events
//! from a full queue, which costs nothing. So nothing announces a reading,
//! and the endpoint says one is always due: the node is read at its own
//! `polling_interval`, or its group's.
//!
//! When it opens the device it checks that each axis is there and states
//! the range the node gives it, and refuses the device otherwise, naming
//! the axis and both ranges: the conversion after the device is written for
//! that range.
//!
//! Not locked against another tcspecial, as a serial line is (see
//! `crate::exclusive`): a sample taken by one takes nothing from another,
//! so two vehicles may read one stick, each its own axes.
//!
//! Only read: nothing is written to the device, so force feedback and
//! lights are not supported.

use tcsos::linux::evdev::EventDevice;
use tcsos::wait::{Ready, Source, Waitable};

use tcsprotocol::node::device::evdev::{Axis, AXIS_BYTES};
use tcsprotocol::{EvdevConfig, TcsError, TcsResult};

use crate::endpoint::{
    wait_for_fds, EndpointReadable, EndpointWaitable, EndpointWritable,
    WaitResult,
};

/// An event device, open for reading its axes.
pub struct EvdevEndpoint {
    /// The node this endpoint belongs to, for its messages.
    what: String,
    /// The open device.
    device: EventDevice,
    /// Its path, for the messages.
    path: String,
    /// The axes a reading gives, in order.
    axes: Vec<Axis>,
}

impl EvdevEndpoint {
    /// Opens the event device the configuration names, and checks that it
    /// has each axis with the range the configuration gives.
    ///
    /// # Arguments
    ///
    /// * `what`   - The node's name, for the endpoint's messages.
    /// * `config` - The device's path and axes.
    ///
    /// # Returns
    ///
    /// The endpoint, with the device open.
    ///
    /// # Errors
    ///
    /// `TcsError::Endpoint` if the device cannot be opened, lacks an axis,
    /// or states a range other than the one given.
    pub fn new(what: &str, config: &EvdevConfig) -> TcsResult<Self> {
        let device = EventDevice::open(&config.path).map_err(|e| {
            TcsError::Endpoint(format!(
                "{what}: cannot open the event device {}: {e}. An event \
                 device is /dev/input/eventN, or a link to one under \
                 /dev/input/by-id; one that cannot be opened is commonly a \
                 controller that is not plugged in, or one whose device \
                 belongs to another user",
                config.path
            ))
        })?;
        for axis in &config.axes {
            check_axis(what, &config.path, &device, axis)?;
        }
        Ok(Self {
            what: what.to_string(),
            device,
            path: config.path.clone(),
            axes: config.axes.clone(),
        })
    }

    /// Makes a second endpoint on the same open device: the writer the
    /// reader is paired with, which has nothing to write.
    ///
    /// # Returns
    ///
    /// The new endpoint.
    ///
    /// # Errors
    ///
    /// `TcsError::Io` if the descriptor cannot be duplicated.
    pub fn try_clone(&self) -> TcsResult<Self> {
        Ok(Self {
            what: self.what.clone(),
            device: self.device.try_clone()?,
            path: self.path.clone(),
            axes: self.axes.clone(),
        })
    }
}

/// Checks that a device has an axis, with the range the node gives it.
///
/// # Arguments
///
/// * `what`   - The node's name, for the message.
/// * `path`   - The device's path, for the message.
/// * `device` - The open device.
/// * `axis`   - The axis, with its range.
///
/// # Errors
///
/// `TcsError::Endpoint` naming the axis where the device does not have it
/// or states another range, both ranges given.
fn check_axis(
    what: &str,
    path: &str,
    device: &EventDevice,
    axis: &Axis,
) -> TcsResult<()> {
    let asked = |e: std::io::Error| {
        TcsError::Endpoint(format!(
            "{what}: cannot ask {path} about its axis {}: {e}",
            axis.name()
        ))
    };
    if !device.has_axis(axis.code).map_err(asked)? {
        return Err(TcsError::Endpoint(format!(
            "{what}: {path} has no axis {}: name only the axes the device \
             has under axes, or point path at the controller that has it",
            axis.name()
        )));
    }
    let stated = device.axis(axis.code).map_err(asked)?;
    if (stated.minimum, stated.maximum) != (axis.minimum, axis.maximum) {
        return Err(TcsError::Endpoint(format!(
            "{what}: {path} states its axis {} runs from {} to {}, and the \
             configuration gives it {} to {}: what follows the device is \
             written for the range given, so either give the device's range \
             under axes and change what converts it, or point path at the \
             controller the configuration was written for",
            axis.name(),
            stated.minimum,
            stated.maximum,
            axis.minimum,
            axis.maximum
        )));
    }
    Ok(())
}

impl EndpointWaitable for EvdevEndpoint {
    fn io_source(&self) -> Source {
        self.device.source()
    }

    /// Waits as a bus does: nothing announces a reading, so a wait on the
    /// device returns when events are queued, which says nothing about
    /// whether a reading is wanted. The node is read on its schedule.
    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointReadable for EvdevEndpoint {
    /// Each axis's value now, four bytes each, most significant first, in
    /// the order of the node's `axes`.
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize> {
        let size = self.axes.len() * AXIS_BYTES;
        let Some(into) = buffer.get_mut(..size) else {
            return Err(TcsError::Endpoint(format!(
                "{}: a reading of {} axes is {size} bytes, more than the {} \
                 there is room for",
                self.what,
                self.axes.len(),
                buffer.len()
            )));
        };
        for (axis, bytes) in
            self.axes.iter().zip(into.as_chunks_mut::<AXIS_BYTES>().0)
        {
            let value = self.device.axis(axis.code).map_err(|e| {
                TcsError::Endpoint(format!(
                    "{}: cannot read the axis {} of {}: {e}",
                    self.what,
                    axis.name(),
                    self.path
                ))
            })?;
            bytes.copy_from_slice(&value.value.to_be_bytes());
        }
        Ok(size)
    }

    /// Always: a reading is the axes as they stand, there whenever it is
    /// asked for, and no descriptor announces one.
    fn due(&self) -> bool {
        true
    }
}

impl EndpointWritable for EvdevEndpoint {
    /// Nothing is written to an event device.
    ///
    /// A link into an evdev node is refused where the configuration is
    /// checked, so nothing reaches this in a run that got as far as
    /// starting; reported all the same rather than quietly dropped.
    fn write(&mut self, _data: &[u8]) -> TcsResult<usize> {
        Err(TcsError::Endpoint(format!(
            "{}: {} is an event device, whose axes are only read: force \
             feedback and lights are not supported",
            self.what, self.path
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device that is not there is reported, and the message says what
    /// is usually wrong.
    #[test]
    fn a_device_that_is_not_there_is_reported() {
        let config = EvdevConfig {
            path: "/dev/input/event-nonesuch".to_string(),
            axes: vec![Axis {
                code: 0,
                minimum: -100,
                maximum: 100,
            }],
        };
        let said = match EvdevEndpoint::new("stick", &config) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("this host has a device called event-nonesuch"),
        };
        assert!(
            said.contains("event-nonesuch") && said.contains("plugged in"),
            "the error should name the device and the usual cause: {said}"
        );
    }

    /// A file that is not an event device is refused when its axes are
    /// asked about, naming the axis.
    #[test]
    fn a_file_that_is_not_an_event_device_is_refused() {
        let file = tempfile::NamedTempFile::new().expect("a temporary file");
        let config = EvdevConfig {
            path: file.path().display().to_string(),
            axes: vec![Axis {
                code: 1,
                minimum: 0,
                maximum: 100,
            }],
        };
        let said = match EvdevEndpoint::new("stick", &config) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("a plain file answered as an event device"),
        };
        assert!(said.contains("ABS_Y"), "{said}");
    }
}
