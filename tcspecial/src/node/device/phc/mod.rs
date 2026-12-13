//! The phc endpoint: a PTP hardware clock, read for its time and its
//! offset from the system's clock.
//!
//! Experimental: run against a netdevsim device's clock by
//! `tests/kernel-dummies.rs`, and against tcs-sim at a `sim_address` by
//! `tests/simulated-devices.rs`; see "What Is Supported and What Is
//! Experimental" in `docs/tcspecial-design.rst`.
//!
//! A reading is the clock's time and its offset from the system's realtime
//! clock, each in nanoseconds as a signed 64-bit number, most significant
//! byte first: see `tcsprotocol::node::device::phc`. The clock is read with
//! the system's in the most precise way its driver gives, found as it is
//! opened and logged, so that a reading's precision can be told from the
//! log: see `tcsos::linux::phc`.
//!
//! Nothing announces a reading, so the endpoint says one is always due: the
//! node is read at its own `polling_interval`, or its group's.
//!
//! Not locked against another tcspecial, as a serial line is (see
//! `crate::exclusive`): a reading taken by one takes nothing from another.
//!
//! Only read: the clock is neither set nor steered.

use log::info;
use tcsos::linux::phc::Clock;
use tcsos::wait::{Ready, Source, Waitable};

use tcsprotocol::node::device::phc::READING_BYTES;
use tcsprotocol::{PhcConfig, TcsError, TcsResult};

use crate::endpoint::{
    wait_for_fds, EndpointReadable, EndpointWaitable, EndpointWritable,
    WaitResult,
};

/// A PTP hardware clock, open for reading.
pub struct PhcEndpoint {
    /// The node this endpoint belongs to, for its messages.
    what: String,
    /// The open clock.
    clock: Clock,
    /// Its path, for the messages.
    path: String,
}

impl PhcEndpoint {
    /// Opens the clock the configuration names, finds how it is read with
    /// the system's clock, and logs that.
    ///
    /// # Arguments
    ///
    /// * `what`   - The node's name, for the endpoint's messages.
    /// * `config` - The clock's path.
    ///
    /// # Returns
    ///
    /// The endpoint, with the clock open.
    ///
    /// # Errors
    ///
    /// `TcsError::Endpoint` if the clock cannot be opened or read.
    pub fn new(what: &str, config: &PhcConfig) -> TcsResult<Self> {
        let clock = Clock::open(&config.path).map_err(|e| {
            TcsError::Endpoint(format!(
                "{what}: cannot open and read the PTP clock {}: {e}. A PTP \
                 clock is /dev/ptpN, which `ethtool -T <interface>` names for \
                 a network interface as its PTP Hardware Clock; one that \
                 cannot be opened commonly belongs to another user, and one \
                 that cannot be read is not a PTP clock",
                config.path
            ))
        })?;
        info!(
            "{what}: the PTP clock {} is read with the system's clock by {}",
            config.path,
            clock.measure().described()
        );
        Ok(Self {
            what: what.to_string(),
            clock,
            path: config.path.clone(),
        })
    }

    /// Makes a second endpoint on the same open clock: the writer the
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
            clock: self.clock.try_clone()?,
            path: self.path.clone(),
        })
    }
}

impl EndpointWaitable for PhcEndpoint {
    fn io_source(&self) -> Source {
        self.clock.source()
    }

    /// Waits as a bus does: nothing announces a reading, and the clock's
    /// descriptor is readable only for the external timestamps this node
    /// does not ask for. The node is read on its schedule.
    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointReadable for PhcEndpoint {
    /// The clock's time and its offset from the system's, eight bytes
    /// each, most significant first.
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize> {
        let Some(into) = buffer.get_mut(..READING_BYTES) else {
            return Err(TcsError::Endpoint(format!(
                "{}: a clock's reading is {READING_BYTES} bytes, more than the \
                 {} there is room for",
                self.what,
                buffer.len()
            )));
        };
        let reading = self.clock.read().map_err(|e| {
            TcsError::Endpoint(format!(
                "{}: cannot read the PTP clock {}: {e}",
                self.what, self.path
            ))
        })?;
        into[..8].copy_from_slice(&reading.time.to_be_bytes());
        into[8..].copy_from_slice(&reading.offset.to_be_bytes());
        Ok(READING_BYTES)
    }

    /// Always: a reading is the clock as it stands, there whenever it is
    /// asked for, and no descriptor announces one.
    fn due(&self) -> bool {
        true
    }
}

impl EndpointWritable for PhcEndpoint {
    /// Nothing is written to a clock.
    ///
    /// A link into a phc node is refused where the configuration is
    /// checked, so nothing reaches this in a run that got as far as
    /// starting; reported all the same rather than quietly dropped.
    fn write(&mut self, _data: &[u8]) -> TcsResult<usize> {
        Err(TcsError::Endpoint(format!(
            "{}: {} is a PTP clock, which is only read: setting or steering \
             it is left to ptp4l and phc2sys",
            self.what, self.path
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clock that is not there is reported, and the message says how to
    /// find the right one.
    #[test]
    fn a_clock_that_is_not_there_is_reported() {
        let config = PhcConfig {
            path: "/dev/ptp-nonesuch".to_string(),
        };
        let said = match PhcEndpoint::new("clock", &config) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("this host has a clock called ptp-nonesuch"),
        };
        assert!(
            said.contains("/dev/ptp-nonesuch") && said.contains("ethtool -T"),
            "{said}"
        );
    }

    /// What is not a clock is refused as it is opened, before a reading
    /// could be made of it.
    #[test]
    fn what_is_not_a_clock_is_refused() {
        let config = PhcConfig {
            path: "/dev/null".to_string(),
        };
        assert!(PhcEndpoint::new("clock", &config).is_err());
    }
}
