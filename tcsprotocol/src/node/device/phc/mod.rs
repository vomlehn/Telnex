//! A phc device: a PTP hardware clock, read for its time and its offset
//! from the system's clock.
//!
//! A PTP hardware clock is a clock a network interface or a timing card
//! keeps, which the Precision Time Protocol steers to a grandmaster's; Linux
//! gives each as `/dev/ptpN`. A `phc` node reads one: whether it agrees with
//! the computer's own clock is what the ground wants of a vehicle whose
//! instruments time-stamp by it. See "Phc Devices: a PTP Hardware Clock" in
//! `docs/tcspecial-design.rst`.
//!
//! Called `phc`, as the kernel and linuxptp (`phc2sys`, `phc_ctl`) call
//! the clock, and not `ptp`, the protocol, which the node does not speak.
//!
//! A reading is [`READING_BYTES`] bytes: the clock's time, then its offset
//! from the system's realtime clock, each in nanoseconds as a signed 64-bit
//! number, most significant byte first. So it states no `read_size`. It is
//! a sample, read on the node's `polling_interval` or its group's.
//!
//! Only read: the clock is neither set nor steered, which `phc2sys` and
//! `ptp4l` do, and a node that did so could disturb the vehicle's time.

use serde::{Deserialize, Serialize};

use crate::endpoint_config::{
    reject_foreign_fields, reject_stream, EndpointConfigResult, GroupKind,
    LinkTerms,
};

/// How many bytes a reading is: the time and the offset, eight each.
pub const READING_BYTES: usize = 16;

/// A phc device's link terms, of which it has none: what it is is its
/// `path`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhcParams;

/// What a phc device says about its link, which is nothing.
///
/// Here all the same: this is where a term belonging to another type of
/// link is refused.
///
/// # Arguments
///
/// * `name` - The node's name, for the messages.
/// * `g`    - The link terms the node gave.
///
/// # Returns
///
/// The group kind.
///
/// # Errors
///
/// A message naming the node for a term of another type, or a rule about
/// where a read ends, which a reading of fixed size has no need of.
pub(crate) fn group_kind_of(
    name: &str,
    g: LinkTerms,
) -> EndpointConfigResult<GroupKind> {
    reject_foreign_fields(name, "phc", &g, &[])?;
    reject_stream(name, "phc", g.stream.is_some())?;
    Ok(GroupKind::Phc(PhcParams))
}

/// The name the kernel gives the PTP clock of a netdevsim device, the
/// kernel's simulated network device: how a dummy clock is told from a
/// real one. From `drivers/ptp/ptp_mock.c`.
pub const DUMMY_CLOCK_NAME: &str = "Mock-up PTP clock";

/// What a simulated run asks to change on a phc node that is a real
/// device.
const TO_SIMULATE: &str =
    "point path at the PTP clock of a netdevsim device, which the kernel \
     calls a Mock-up PTP clock, or give a sim_address for tcs-sim to send \
     its readings to";

/// Judges whether a PTP clock is a dummy device: the clock of a netdevsim
/// device, named [`DUMMY_CLOCK_NAME`]. See [`crate::simulate`].
///
/// # Arguments
///
/// * `host` - The host, whose `/sys` is read.
/// * `path` - The clock's path, from the node's `path`.
///
/// # Returns
///
/// The judgement, with what to change if it is a real device.
pub fn judged(
    host: &crate::simulate::Host,
    path: &str,
) -> crate::simulate::Judged {
    match host.device_of(path) {
        Ok(device) => clock_judged(path, &device),
        Err(found) => found.judged("path", TO_SIMULATE),
    }
}

/// Judges a PTP clock by the name the kernel gives it.
///
/// # Arguments
///
/// * `path`   - The clock's path, for the messages.
/// * `device` - The clock's directory under `/sys`, which holds its name.
///
/// # Returns
///
/// A dummy device when it is a netdevsim device's clock, cannot-tell when
/// it has no name, and hardware otherwise.
fn clock_judged(
    path: &str,
    device: &std::path::Path,
) -> crate::simulate::Judged {
    use crate::simulate::{read_line, Judged};
    let Some(name) = read_line(&device.join("clock_name")) else {
        return Judged::cannot_tell(
            format!(
                "{path} has no clock_name in {}: it is not a PTP clock",
                device.display()
            ),
            "path",
            TO_SIMULATE,
        );
    };
    if name == DUMMY_CLOCK_NAME {
        Judged::dummy(
            format!("{path} is a {name}, a netdevsim device's"),
            "path",
            TO_SIMULATE,
        )
    } else {
        Judged::hardware(
            format!("{path} is {name}, a real PTP clock"),
            "path",
            TO_SIMULATE,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulate::Verdict;

    /// Only a netdevsim device's clock is a dummy device; a network
    /// card's is a real one, and a device with no clock name says nothing.
    #[test]
    fn only_a_mock_up_clock_is_a_dummy() {
        let sys = tempfile::tempdir().unwrap();
        let make = |dir: &str, name: Option<&str>| {
            let clock = sys.path().join(dir);
            tcsos::fs::create_dir_all(&clock).unwrap();
            if let Some(name) = name {
                tcsos::fs::write(clock.join("clock_name"), format!("{name}\n"))
                    .unwrap();
            }
            clock
        };
        let mock = make("devices/netdevsim0/ptp/ptp1", Some(DUMMY_CLOCK_NAME));
        let card = make(
            "devices/pci0000:00/0000:00:14.3/ptp/ptp0",
            Some("iwlwifi-PTP"),
        );
        let none = make("devices/virtual/misc/other", None);
        let verdict = |device: &std::path::Path| {
            clock_judged("/dev/ptp1", device).verdict
        };
        assert_eq!(verdict(&mock), Verdict::Dummy);
        assert_eq!(verdict(&card), Verdict::Hardware);
        assert_eq!(verdict(&none), Verdict::CannotTell);
    }
}
