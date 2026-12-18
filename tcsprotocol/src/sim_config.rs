//! The simulator's own configuration file
//!
//! A tcspecial configuration file describes devices: which data handlers
//! exist, how tcspecial reaches each one, and how big its packets are. None of
//! that is enough to simulate one. How fast a device produces packets, and how
//! the simulator divides a packet into segments, are properties of the
//! simulation rather than of the device, so they are carried here instead.
//!
//! The two files are joined by name. A simulated device names the data handler
//! it simulates, and may name a group to take its settings from:
//!
//! ```yaml
//! simulated_device_groups:
//!   - group: steady_1hz
//!     packet_interval: 1 s
//!     segment_interval: 1 s
//!
//! simulated_devices:
//!   - type network:
//!       - device: DH0
//!         protocol: udp
//!         group: steady_1hz
//!       - device: DH3
//!         protocol: tcp
//!         packet_interval: 500 ms
//! ```
//!
//! The simulated devices are grouped by type, as a configuration's nodes
//! are, and a group is named by the word `group`: see [`crate::sim_handler`].
//! The kind and the transport are the device configuration's, not this
//! file's: they are stated here only so that a simulator file paired with the
//! wrong tcspecial configuration is an error rather than a run that produces
//! nothing. Nothing in the file is in an order that means anything: its
//! devices and its groups are held in name order.
//!
//! A group carries what several simulated devices have in common; a device
//! overrides any of it for itself. The format is chosen from the file
//! extension by [`ConfigFormat::from_data_path`], so the same configuration
//! can be written in YAML or XML; a simulator file keeps its language's
//! extension, `.yaml`, where a tcspecial configuration's is `.ytcs`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use tcsos::time::Duration;

use crate::node::physical::setting::{
    quantity, size_of, time_of, wander_of, Wander,
};
use crate::node::physical::terminal::{At, Direction, Kind, Side, Terminal};
use crate::node::physical::{Model, PhysicalProblem, WorldSection};
use crate::simulate::Mode;
use crate::verify::About;
use crate::{
    one_host, ConfigFormat, DHConfig, DHType, EndpointConfig, NetworkProtocol,
    TcsError, TcsResult,
};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

/// What can be wrong with a simulator configuration, once it has parsed.
///
/// Every one of these is a file that would otherwise simulate the wrong thing
/// quietly: a device nobody drives, a name that matches nothing, or a rate
/// that was never stated.
#[derive(Debug, PartialEq, Eq)]
pub enum SimConfigError {
    /// Two groups, or two simulated devices, share a name.
    Duplicate { what: &'static str, name: String },
    /// A simulated device names a group the file does not define.
    UnknownGroup { device: String, group: String },
    /// A simulated device names no data handler of the tcspecial
    /// configuration.
    UnknownDevice { device: String },
    /// A data handler has no simulated device to drive it.
    Unsimulated { handler: String },
    /// A simulated device with no `simulate`, from itself or its group.
    SimulateUnstated { device: String },
    /// A simulated device that states `simulate` and names a group that
    /// states it too.
    SimulateTwice { device: String, group: String },
    /// Something wrong with the physical model, or with how the simulated
    /// devices are joined to it: a component whose figures cannot be read,
    /// that nothing is joined to, or whose input is driven twice.
    BadPhysical(PhysicalProblem),
    /// A device whose connection to the physical model is not one.
    BadAttachment { device: String, why: String },
    /// A group is defined that no simulated device names.
    ///
    /// Reported in the wording the endpoint and device configuration formats
    /// use for the same rule, so that one rule reads as one rule wherever it
    /// is met.
    UnusedGroup { group: String },
    /// Neither a simulated device nor its group states a packet interval.
    NoPacketInterval { device: String },
    /// A triggered device was given a packet interval, which it has nothing
    /// to do with: it sends when it is asked.
    IntervalForATriggeredDevice {
        device: String,
        setting: &'static str,
    },
    /// A device that is only driven was given a packet interval, which it
    /// has nothing to do with: it sends nothing.
    IntervalForADrivenDevice {
        device: String,
        setting: &'static str,
    },
    /// A device was given a polling interval, and nothing of it is polled.
    NothingPolled { device: String, why: &'static str },
    /// A segment larger than the packet it is a piece of.
    SegmentLargerThanPacket {
        device: String,
        segment: u32,
        packet: usize,
    },
    /// A setting that is a length of time and does not read as one.
    NotAnInterval {
        device: String,
        setting: &'static str,
        why: String,
    },
    /// A percentage outside nought to a hundred.
    NotAPercentage {
        device: String,
        setting: &'static str,
        given: u32,
    },
    /// A fault a device of this kind cannot have.
    FaultForTheWrongDevice {
        device: String,
        fault: &'static str,
        why: &'static str,
    },
    /// A simulated device that does not say what kind of device it is.
    NoKind { device: String, actually: DHType },
    /// A word that names no kind of device.
    NoSuchKind { device: String, given: String },
    /// The two files disagree about what kind of device this is.
    KindMismatch {
        device: String,
        in_device_file: DHType,
        in_sim_file: DHType,
    },
    /// A device's entry under another maker or part than its node is
    /// under in the configuration, or under none where it is under one.
    PartMismatch {
        device: String,
        in_device_file: Option<crate::graph::PartOf>,
        in_sim_file: Option<crate::graph::PartOf>,
    },
    /// A network device that does not say which transport.
    NoProtocol {
        device: String,
        actually: NetworkProtocol,
    },
    /// A word that names no transport.
    NoSuchProtocol { device: String, given: String },
    /// The two files disagree about the transport.
    ProtocolMismatch {
        device: String,
        in_device_file: NetworkProtocol,
        in_sim_file: NetworkProtocol,
    },
    /// A setting that belongs to a network device, stated by a device of
    /// some other kind.
    NotForThisKind {
        device: String,
        kind: DHType,
        setting: &'static str,
    },
    /// An address of its own, stated for a device that has none to bind.
    NoAddressOfItsOwn {
        device: String,
        setting: &'static str,
        why: &'static str,
    },
    /// A device asked to bind the very socket its handler binds.
    OneSocketForBothEnds { device: String, what: String },
    /// A `own_address` that is not `host:port`, a host, or a path.
    BadOwnAddress { device: String, why: String },
    /// Where the device is, written here, where it is not decided.
    TheOtherFilesBusiness {
        what: &'static str,
        name: String,
        given: &'static str,
    },
    /// A setting there was before a simulated device was joined to the
    /// physical model by a terminal, told what it is now.
    MovedSetting {
        what: &'static str,
        name: String,
        given: &'static str,
    },
    /// A word that is not a setting at all, which is what a misspelled
    /// setting looks like.
    NoSuchSetting {
        what: &'static str,
        name: String,
        given: String,
    },
    /// A device the simulator has no way to simulate.
    ///
    /// A rule about the simulator rather than about either file, and asked
    /// here all the same: tcs-sim refuses such a device as it starts, and a
    /// pair of files `tcs-verify` passed would otherwise be a pair tcs-sim will
    /// not run. `why` is the whole sentence, from [`simulable`].
    CannotSimulate { device: String, why: String },
}

impl fmt::Display for SimConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SimConfigError::Duplicate { what, name } => {
                write!(f, "{} \"{}\" is defined more than once", what, name)
            }
            SimConfigError::UnknownGroup { device, group } => write!(
                f,
                "simulated device \"{}\" names group \"{}\", which is not \
                 defined",
                device, group
            ),
            SimConfigError::UnknownDevice { device } => write!(
                f,
                "\"{}\" is simulated, but the device configuration has no \
                 data handler of that name",
                device
            ),
            SimConfigError::SimulateUnstated { device } => write!(
                f,
                "\"{device}\" says nowhere whether it is simulated: give it \
                 simulate: true for tcs-sim to simulate it, or simulate: \
                 false for the real device, or give it to a group that says"
            ),
            SimConfigError::SimulateTwice { device, group } => write!(
                f,
                "\"{device}\" states simulate, and so does its group \"\
                 {group}\": a device does not override its group's simulate, \
                 so take it out of one of the two -- out of the device, or \
                 out of the group and into each device in it"
            ),
            SimConfigError::Unsimulated { handler } => write!(
                f,
                "data handler \"{}\" has no simulated device: add one naming \
                 it, or remove the handler",
                handler
            ),
            SimConfigError::UnusedGroup { group } => write!(
                f,
                "simulated device group \"{}\" is named by no simulated \
                 device: name it from one, or remove the group",
                group
            ),
            SimConfigError::NotAnInterval {
                device,
                setting,
                why,
            } => write!(f, "simulated device \"{device}\": {setting}: {why}"),
            SimConfigError::IntervalForADrivenDevice { device, setting } => {
                write!(
                f,
                "simulated device \"{device}\" is only driven -- the vehicle \
                 writes to it and reads nothing from it -- so it sends \
                 nothing, and {setting} governs nothing: take it out"
            )
            }
            SimConfigError::NothingPolled { device, why } => write!(
                f,
                "simulated device \"{device}\" states polling_interval, and \
                 tcs-sim polls nothing of it: {why}. Take polling_interval \
                 out"
            ),
            SimConfigError::SegmentLargerThanPacket {
                device,
                segment,
                packet,
            } => write!(
                f,
                "simulated device \"{device}\": segment_size is {segment} \
                 bytes, and a segment is a piece of a packet, which is \
                 {packet}: make segment_size {packet} or less, or leave it \
                 out for one segment a packet"
            ),
            SimConfigError::NoPacketInterval { device } => write!(
                f,
                "simulated device \"{}\" has no packet interval: state one \
                 for it or in the group it names",
                device
            ),
            SimConfigError::NotAPercentage {
                device,
                setting,
                given,
            } => write!(
                f,
                "simulated device \"{}\" gives {} as {}, which is a \
                 percentage: nought to a hundred",
                device, given, setting
            ),
            SimConfigError::FaultForTheWrongDevice { device, fault, why } => {
                write!(
                f,
                "simulated device \"{}\" asks for {}, which it cannot have: \
                 {}",
                device, fault, why
            )
            }
            SimConfigError::NoSuchSetting { what, name, given } => write!(
                f,
                "{} \"{}\" states \"{}\", which is not a setting. A word this \
                 file does not know is refused rather than ignored: a \
                 misspelled setting that was ignored would have the simulator \
                 do something other than what the file asked for, and say \
                 nothing",
                what, name, given
            ),
            SimConfigError::NoKind { device, actually } => write!(
                f,
                "simulated device \"{}\" does not say what kind of device it \
                 simulates: write it under type {}, as the device \
                 configuration does. It is stated in both files so that the \
                 two can be checked against each other, which is the only \
                 thing that catches a simulator file paired with the wrong \
                 tcspecial configuration",
                device,
                actually.spelling()
            ),
            SimConfigError::NoSuchKind { device, given } => write!(
                f,
                "simulated device \"{}\" is a \"{}\" device, which is not a \
                 kind: expected {}",
                device,
                given,
                DHType::spellings()
            ),
            SimConfigError::KindMismatch {
                device,
                in_device_file,
                in_sim_file,
            } => write!(
                f,
                "simulated device \"{}\" is written under type {} here and \
                 under type {} in the device configuration. Both files \
                 describe the one device, so they cannot disagree about its \
                 kind: either this is not the tcspecial configuration these \
                 settings were written for, or one of the two has been changed \
                 and the other has not",
                device,
                in_sim_file.spelling(),
                in_device_file.spelling()
            ),
            SimConfigError::PartMismatch {
                device,
                in_device_file,
                in_sim_file,
            } => {
                let said = |part: &Option<crate::graph::PartOf>| match part {
                    Some(part) => format!(
                        "under manufacturer {} and part {}",
                        part.manufacturer, part.part
                    ),
                    None => "under no maker".to_string(),
                };
                write!(
                    f,
                    "simulated device \"{device}\" is written {} here and \
                     {} in the device configuration. Both files describe \
                     the one device, so they cannot disagree about what \
                     part it is: write it under the same maker and part in \
                     both",
                    said(in_sim_file),
                    said(in_device_file)
                )
            }
            SimConfigError::NoProtocol { device, actually } => write!(
                f,
                "simulated device \"{}\" is a network device and does not \
                 say which transport: state protocol: {}, as the device \
                 configuration does. Which transport it is decides what the \
                 device can be made to do -- only a stream can be hung up on, \
                 and only a stream can be triggered -- so a network device \
                 states it in both files",
                device,
                actually.spelling()
            ),
            SimConfigError::NoSuchProtocol { device, given } => write!(
                f,
                "simulated device \"{}\" speaks \"{}\", which is not a \
                 protocol: expected {}",
                device,
                given,
                NetworkProtocol::spellings()
            ),
            SimConfigError::ProtocolMismatch {
                device,
                in_device_file,
                in_sim_file,
            } => write!(
                f,
                "simulated device \"{}\" speaks {} here and {} in the device \
                 configuration. The transport decides how the device is \
                 reached and what it can be asked to do, so the two files \
                 cannot disagree about it",
                device,
                in_sim_file.spelling(),
                in_device_file.spelling()
            ),
            SimConfigError::NotForThisKind {
                device,
                kind,
                setting,
            } => write!(
                f,
                "simulated device \"{}\" is a {} device and states {}, which \
                 only a network device has",
                device,
                kind.spelling(),
                setting
            ),
            SimConfigError::NoAddressOfItsOwn {
                device,
                setting,
                why,
            } => write!(
                f,
                "simulated device \"{}\" states {}, which it has no use for: \
                 {}",
                device, setting, why
            ),
            SimConfigError::BadOwnAddress { device, why } => {
                write!(f, "simulated device \"{device}\": own_address: {why}")
            }
            SimConfigError::OneSocketForBothEnds { device, what } => write!(
                f,
                "simulated device \"{}\" would bind {}, which is the \
                 handler's own end of the link: a socket cannot be bound \
                 twice, and the two ends of a link are two sockets",
                device, what
            ),
            SimConfigError::TheOtherFilesBusiness { what, name, given } => {
                write!(
                    f,
                    "{} \"{}\" states {}, which belongs in the tcspecial \
                     configuration file: the simulator takes where a device \
                     is from there. What this file may say is where the \
                     device answers from -- own_address, the device's \
                     own end of the link -- which nothing else states",
                    what, name, given
                )
            }
            SimConfigError::CannotSimulate { why, .. } => write!(f, "{why}"),
            SimConfigError::BadPhysical(problem) => write!(f, "{problem}"),
            SimConfigError::MovedSetting { what, name, given } => write!(
                f,
                "{what} \"{name}\" states {given}, which is no longer a \
                 setting: {MOVED_ATTACHMENT}"
            ),
            SimConfigError::BadAttachment { device, why } => {
                write!(f, "simulated device \"{device}\": {why}")
            }
            SimConfigError::IntervalForATriggeredDevice { device, setting } => {
                write!(
                    f,
                    "simulated device \"{}\" is triggered, so it sends when \
                 tcspecial asks and has no timing of its own: {} belongs to a \
                 device that sends on its own, and the rate a triggered one \
                 is asked at is polling_interval in the device configuration",
                    device, setting
                )
            }
        }
    }
}

impl SimConfigError {
    /// Which entry of the file this is about, which is how `tcs-verify` finds
    /// the line it belongs to. See [`crate::verify`].
    ///
    /// A handler nothing simulates is the one that is about no entry: there
    /// is nothing in the file to point at, the mistake being that an entry is
    /// missing, so it is reported against the section the entry belongs in.
    ///
    /// # Returns
    ///
    /// The device, group or section of the simulator file the problem is
    /// about.
    pub fn about(&self) -> About {
        // Two of these name a device or a group according to what they were
        // asked about, the rule being the same for both.
        let either = |what: &str, name: &str| {
            if what.contains("group") {
                About::SimGroup(name.to_string())
            } else {
                About::SimDevice(name.to_string())
            }
        };

        match self {
            SimConfigError::Duplicate { what, name } => either(what, name),
            SimConfigError::TheOtherFilesBusiness { what, name, .. } => {
                either(what, name)
            }
            SimConfigError::NoSuchSetting { what, name, .. }
            | SimConfigError::MovedSetting { what, name, .. } => {
                either(what, name)
            }

            SimConfigError::UnusedGroup { group } => {
                About::SimGroup(group.clone())
            }

            SimConfigError::Unsimulated { .. } => {
                About::Section("simulated_devices")
            }

            SimConfigError::UnknownGroup { device, .. }
            | SimConfigError::UnknownDevice { device }
            | SimConfigError::SimulateUnstated { device }
            | SimConfigError::SimulateTwice { device, .. }
            | SimConfigError::NoPacketInterval { device }
            | SimConfigError::NotAnInterval { device, .. }
            | SimConfigError::SegmentLargerThanPacket { device, .. }
            | SimConfigError::IntervalForATriggeredDevice { device, .. }
            | SimConfigError::IntervalForADrivenDevice { device, .. }
            | SimConfigError::NothingPolled { device, .. }
            | SimConfigError::NotAPercentage { device, .. }
            | SimConfigError::FaultForTheWrongDevice { device, .. }
            | SimConfigError::NoKind { device, .. }
            | SimConfigError::NoSuchKind { device, .. }
            | SimConfigError::KindMismatch { device, .. }
            | SimConfigError::PartMismatch { device, .. }
            | SimConfigError::NoProtocol { device, .. }
            | SimConfigError::NoSuchProtocol { device, .. }
            | SimConfigError::ProtocolMismatch { device, .. }
            | SimConfigError::NotForThisKind { device, .. }
            | SimConfigError::NoAddressOfItsOwn { device, .. }
            | SimConfigError::OneSocketForBothEnds { device, .. }
            | SimConfigError::BadOwnAddress { device, .. }
            | SimConfigError::CannotSimulate { device, .. }
            | SimConfigError::BadAttachment { device, .. } => {
                About::SimDevice(device.clone())
            }
            // A component is not a device and not a group: it is in the
            // physical model, which is where a reader should be sent.
            SimConfigError::BadPhysical(problem) => problem.about(),
        }
    }
}

impl std::error::Error for SimConfigError {}

/// What a simulated device says for "as fast as it can be driven".
///
/// A word rather than a length of time, because the length of time it would be
/// is nought, and nought is no interval at all: every other reader of a length
/// of time in these files refuses it -- see [`crate::graph::parse_interval`] --
/// and a value that means "the fastest thing this software does" here and is
/// refused everywhere else is one a file can arrive at by accident. An
/// interval computed to nothing, or a field cleared to a zero, then asks for
/// packets without pause and reads as though somebody chose it.
///
/// Said of how often a packet is produced and how often the segments of one
/// are, those being the two settings where it means anything.
pub const CONTINUOUS: &str = "continuous";

/// A nought where a length of time may not be one, told what to write.
///
/// The grammar's complaint says what is wrong -- nought is no interval -- and
/// this adds what the file probably meant, which depends on the setting: the
/// word for a device driven as fast as it can be, and nothing at all for a
/// fault that is no fault.
///
/// # Arguments
///
/// * `e`       - The complaint about the setting.
/// * `instead` - What the file probably meant, for a nought.
///
/// # Returns
///
/// `e` with `instead` added, if it is a complaint about a nought interval;
/// `e` as it was otherwise.
fn nought_says(e: SimConfigError, instead: &str) -> SimConfigError {
    match e {
        SimConfigError::NotAnInterval {
            device,
            setting,
            why,
        } if why.contains("no interval at all") => {
            SimConfigError::NotAnInterval {
                device,
                setting,
                why: format!("{why}: {instead}"),
            }
        }
        other => other,
    }
}

/// A percentage, or the complaint that it is not one.
///
/// # Arguments
///
/// * `device`  - The device's name, for the complaint.
/// * `setting` - The setting's name, for the complaint.
/// * `given`   - The percentage, if the file stated one.
///
/// # Returns
///
/// The percentage, or 0 where none was stated.
///
/// # Errors
///
/// [`SimConfigError::NotAPercentage`] if it is more than 100.
fn a_percentage(
    device: &str,
    setting: &'static str,
    given: Option<u32>,
) -> Result<u32, SimConfigError> {
    match given {
        None => Ok(0),
        Some(percent) if percent <= 100 => Ok(percent),
        Some(given) => Err(SimConfigError::NotAPercentage {
            device: device.to_string(),
            setting,
            given,
        }),
    }
}

/// Whether the simulator has a way to simulate this device, and what to say
/// where it has not.
///
/// Here rather than in tcs-sim, which is the program that cannot do it, so
/// that the one rule is asked by everything that reads the pair: tcs-sim as it
/// starts, and `tcs-verify` and tcs-moc through [`SimConfigFile::problems`].
/// A pair the verifier passed and the simulator refused would be a verifier
/// nobody could trust.
///
/// # Arguments
///
/// * `dh` - The device's data handler, as the tcspecial configuration has it.
///
/// # Returns
///
/// `Ok(())` if the simulator can simulate it.
///
/// # Errors
///
/// What to say, if it is on a synchronous line or an event device with no
/// `sim_address`, on a raw socket, too large a packet, or triggered on a
/// device file or an I2C bus.
pub fn simulable(dh: &DHConfig) -> Result<(), String> {
    // The one type nothing here can simulate at its own endpoint. Every other
    // has a dummy device in the kernel or a simulated one tcs-sim makes: vcan
    // for a CAN bus, i2c-stub for a bus device, gpio-sim for discrete lines, a
    // pty for a line or a buffer. A synchronous line has none -- there is no
    // virtual HDLC interface -- so what is said is that, rather than a device
    // that looks simulated and is not.
    //
    // Unless its node gives a sim_address: then tcspecial reaches it over UDP
    // when the run simulates, and the simulator answers there.
    if let EndpointConfig::Hdlc(hdlc) = &dh.endpoint {
        if dh.sim_address.is_none() {
            return Err(format!(
                "simulated device \"{}\" is on a synchronous line ({}), and \
                 the kernel has no dummy device for one: give its node a \
                 sim_address, such as 127.0.0.1:7950, for tcspecial to reach \
                 it over UDP when it is simulated, or leave it to a card \
                 -- a wanxl, a pci200syn, a pc300too or a FarSync -- with \
                 simulate: false",
                dh.name.0, hdlc.interface
            ));
        }
    }

    // An event device with no sim_address is simulated by its dummy
    // device, an event device tcs-sim makes through uinput: see
    // "Evdev Devices: a Joystick" in docs/tcs-sim-design.rst.

    // Nor, yet, a USB device's. Its dummy device is one played through
    // raw-gadget on dummy_hcd, which lives only while the program playing
    // it holds it, and tcs-sim does not play one yet: see "Usb Devices: a
    // Vendor-Specific Device" in docs/tcspecial-design.rst. So it is reached
    // at its sim_address, where the simulator sends its readings, or not
    // simulated at all.
    if let EndpointConfig::Usb(usb) = &dh.endpoint {
        if dh.sim_address.is_none() {
            return Err(format!(
                "simulated device \"{}\" is a USB device ({}), whose dummy \
                 device tcs-sim does not play yet: give its node a \
                 sim_address, such as 127.0.0.1:7950, for tcs-sim to send \
                 its readings to, or take it out of the simulator file",
                dh.name.0,
                crate::node::device::usb::named(usb)
            ));
        }
    }

    // Nor a Bluetooth sensor's, which has no dummy device yet: see
    // "Bluetooth Devices: a Sensor's Characteristic" in
    // docs/tcspecial-design.rst. So it is reached at its sim_address, where
    // the simulator sends its readings, or not simulated at all.
    if let EndpointConfig::Bluetooth(bt) = &dh.endpoint {
        if dh.sim_address.is_none() {
            return Err(format!(
                "simulated device \"{}\" is a Bluetooth sensor ({}), which \
                 has no dummy device yet: give its node a sim_address, such \
                 as 127.0.0.1:7960, for tcs-sim to send its readings to, or \
                 take it out of the simulator file",
                dh.name.0,
                crate::node::device::bluetooth::named(bt)
            ));
        }
    }

    // Nor a PTP clock's. Its dummy device is a netdevsim device's clock,
    // which root makes, and whose time is the kernel's to keep: tcs-sim
    // could not give it a reading to report. So it is reached at its
    // sim_address, where the simulator sends its readings, or not simulated
    // at all, and a netdevsim clock is flown against as it stands.
    if let EndpointConfig::Phc(phc) = &dh.endpoint {
        if dh.sim_address.is_none() {
            return Err(format!(
                "simulated device \"{}\" is a PTP clock ({}), which tcs-sim \
                 cannot make: give its node a sim_address, such as \
                 127.0.0.1:7950, for tcs-sim to send its readings to, a time \
                 and an offset of eight bytes each, or take it out of the \
                 simulator file",
                dh.name.0, phc.path
            ));
        }
    }

    // Nor a camera's. Its dummy device is one of vivid's, which root
    // makes, and whose frames are the kernel's test patterns: tcs-sim could
    // not give it a frame to show. So it is reached at its sim_address,
    // where the simulator sends its frames, or not simulated at all, and a
    // vivid device is flown against as it stands.
    if let EndpointConfig::V4l2(v4l2) = &dh.endpoint {
        if dh.sim_address.is_none() {
            return Err(format!(
                "simulated device \"{}\" is a camera ({}), which tcs-sim \
                 cannot make: give its node a sim_address, such as \
                 127.0.0.1:7960, for tcs-sim to send its frames to, or take \
                 it out of the simulator file",
                dh.name.0, v4l2.path
            ));
        }
    }

    // Nor a raw socket's. One cannot be opened without CAP_NET_RAW, and on one
    // host every raw socket of a protocol hears every datagram of it -- the
    // vehicle's own included -- so a simulated one beside tcspecial would be
    // each end reading its own words back. A raw device is reached on the
    // network it is really on.
    if let EndpointConfig::Network(net) = &dh.endpoint {
        if let NetworkProtocol::Raw(protocol) = net.protocol {
            return Err(format!(
                "simulated device \"{}\" is reached on a raw socket (IP \
                 protocol {protocol} from {}), which nothing here can \
                 simulate: a raw socket needs CAP_NET_RAW, and on one host \
                 every raw socket of a protocol hears every datagram of it, \
                 its own included. Take it out of the simulator file; \
                 tcspecial reaches it directly",
                dh.name.0, net.address
            ));
        }
    }

    if u32::try_from(dh.packet_size).is_err() {
        return Err(format!(
            "{} has a packet size too large to simulate",
            dh.name.0
        ));
    }

    // A device that answers requests has to be able to hear one. Two kinds
    // cannot: tcspecial opens a device file and reads it, so there is nothing
    // for the simulator to be written to, and an I2C master's read is the
    // trigger itself, which a second master on the bus cannot see. Refused
    // rather than simulated as a device that answers nothing, which would
    // look exactly like a handler whose polling had stopped working.
    if dh.mode.polling().is_some() {
        let cannot = match &dh.endpoint {
            EndpointConfig::DeviceFile(_) => {
                Some("a device, which tcspecial reads directly")
            }
            EndpointConfig::I2c(_) => {
                Some("a bus, where the master's own read is the trigger")
            }
            // A sensor on a thermal mass is one too, unless it is reached at
            // its sim_address, where the simulator hears what it is sent.
            EndpointConfig::I2cTmass(_) if dh.sim_address.is_none() => {
                Some("a bus, where the master's own read is the trigger")
            }
            _ => None,
        };
        if let Some(cannot) = cannot {
            return Err(format!(
                "{} is triggered, but the simulator cannot simulate a \
                 triggered device on {cannot}",
                dh.name.0
            ));
        }
    }

    Ok(())
}

/// Whether a device of this kind has a connection it could close.
///
/// A stream has one: the handler connects and the device may hang up. A
/// datagram socket has none, and the kinds the handler opens rather than
/// connects to -- a device file, a bus, a line -- have nothing to hang up
/// either.
///
/// # Arguments
///
/// * `endpoint` - The device's endpoint.
///
/// # Returns
///
/// Whether it is a TCP or Unix stream socket.
fn has_a_connection(endpoint: &EndpointConfig) -> bool {
    matches!(
        endpoint,
        EndpointConfig::Network(net)
            if matches!(
                net.protocol,
                NetworkProtocol::Tcp | NetworkProtocol::UnixStream
            )
    )
}

/// Refuse a word that is not a setting.
///
/// The settings are flattened into the group and the device that carry them,
/// and serde cannot refuse an unknown field of a flattened structure, so what
/// is left over is collected and reported here instead.
///
/// # Arguments
///
/// * `what`    - What the entry is, for the complaint: "simulated device" or
///               "simulated device group".
/// * `name`    - The entry's name.
/// * `unknown` - The words the entry states that serde left over.
///
/// # Returns
///
/// `Ok(())` if there are none.
///
/// # Errors
///
/// [`SimConfigError::TheOtherFilesBusiness`] for the first if it belongs to
/// another file, and [`SimConfigError::NoSuchSetting`] if it is no setting.
fn nothing_unknown(
    what: &'static str,
    name: &str,
    unknown: &BTreeMap<String, IgnoredAny>,
) -> Result<(), SimConfigError> {
    let Some(given) = unknown.keys().next() else {
        return Ok(());
    };

    // What the device configuration states. Someone writing a simulator
    // file beside one, or copying from it, writes them the way that file does
    // -- so they are named here and answered with the file they belong in,
    // rather than reported as words nothing knows.
    if let Some(given) = ["address", "port", "device_interface"]
        .iter()
        .find(|plain| *plain == given)
    {
        return Err(SimConfigError::TheOtherFilesBusiness {
            what,
            name: name.to_string(),
            given,
        });
    }

    // What a simulated device said to be joined to a thermal mass, before the
    // model was made of parts: told what it says now.
    if let Some(given) = MOVED_SETTINGS.iter().find(|moved| *moved == given) {
        return Err(SimConfigError::MovedSetting {
            what,
            name: name.to_string(),
            given,
        });
    }

    Err(SimConfigError::NoSuchSetting {
        what,
        name: name.to_string(),
        given: given.clone(),
    })
}

/// The settings that joined a simulated device to a thermal mass, which a file
/// still saying is told [`MOVED_ATTACHMENT`].
const MOVED_SETTINGS: &[&str] = &[
    "reads",
    "output",
    "heats",
    "input",
    "rate",
    "ripple",
    "ripple_time",
];

/// What a simulated device still joined to a thermal mass the old way is told.
pub const MOVED_ATTACHMENT: &str = "a simulated device is joined to the \
    physical model by the terminal it is connected to, connects: \
    zone.temperature for a sensor or connects: heater_1.on for a heater, and a \
    heater's power and ripple are the heater component's, in the physical \
    model";

/// Check this entry against the device it names.
///
/// The kind always, and the transport for a network device. Everything else
/// in a simulator file is a property of the simulation and so is this file's
/// to decide; these two are the device's own and are stated here only to be
/// compared, which is why a disagreement is an error rather than an override.
///
/// # Arguments
///
/// * `name`       - The device's name.
/// * `settings`   - What this file says of it, laid over its group's.
/// * `endpoint`   - Its endpoint, from the tcspecial configuration.
/// * `triggered`  - Whether it is a device that is asked.
/// * `sends_from` - Its node's `sends_from`, if it states one.
///
/// # Returns
///
/// `Ok(())` if the entry agrees with the device.
///
/// # Errors
///
/// A [`SimConfigError`] if the entry states no kind, a kind that is not one
/// or not the device's, a transport or address for a kind that has none, a
/// transport that is not the device's, or an address of its own where the
/// device is the end that waits or its node states `sends_from`.
fn what_it_is(
    name: &str,
    settings: &SimSettings,
    endpoint: &EndpointConfig,
    triggered: bool,
    sends_from: Option<&crate::SendsFrom>,
) -> Result<(), SimConfigError> {
    let actually = endpoint.kind();

    let stated = match settings.dh_type.as_deref() {
        Some(text) => DHType::from_spelling(text).ok_or_else(|| {
            SimConfigError::NoSuchKind {
                device: name.to_string(),
                given: text.to_string(),
            }
        })?,
        None => {
            return Err(SimConfigError::NoKind {
                device: name.to_string(),
                actually,
            })
        }
    };

    if stated != actually {
        return Err(SimConfigError::KindMismatch {
            device: name.to_string(),
            in_device_file: actually,
            in_sim_file: stated,
        });
    }

    // A transport and an address belong to a network device and to no other
    // kind, so for every other kind the question is whether any of them was
    // stated at all.
    let EndpointConfig::Network(network) = endpoint else {
        let foreign = [
            ("a protocol", settings.protocol.is_some()),
            ("own_address", settings.own_address.is_some()),
        ];
        return match foreign.iter().find(|(_, stated)| *stated) {
            Some((setting, _)) => Err(SimConfigError::NotForThisKind {
                device: name.to_string(),
                kind: actually,
                setting,
            }),
            None => Ok(()),
        };
    };

    // Nothing simulates a raw socket's device -- see `simulable`, which is
    // asked next and says so -- so there is nothing here to compare.
    if let NetworkProtocol::Raw(_) = network.protocol {
        return Ok(());
    }

    let stated = match settings.protocol.as_deref() {
        Some(text) => {
            NetworkProtocol::from_spelling(text).ok_or_else(|| {
                SimConfigError::NoSuchProtocol {
                    device: name.to_string(),
                    given: text.to_string(),
                }
            })?
        }
        None => {
            return Err(SimConfigError::NoProtocol {
                device: name.to_string(),
                actually: network.protocol,
            })
        }
    };

    if stated != network.protocol {
        return Err(SimConfigError::ProtocolMismatch {
            device: name.to_string(),
            in_device_file: network.protocol,
            in_sim_file: stated,
        });
    }

    // Where the device is. Stated or not, as the file likes: a kind and a
    // transport are what tell two device sets apart whatever else they
    // share, where an address is commonly the same in both and so would be
    // duplication asked for and nothing caught. Stated, it is compared.
    let named_by_a_path = matches!(
        network.protocol,
        NetworkProtocol::UnixStream | NetworkProtocol::UnixDgram
    );

    // And the socket this device binds for itself, which only the kinds
    // that reach out to a waiting handler have: a stream device is the end
    // that waits, so it binds the address the device configuration gives and
    // another stated here would be two answers to where it is.
    let datagram = matches!(
        network.protocol,
        NetworkProtocol::Udp | NetworkProtocol::UnixDgram
    );
    if !datagram && settings.own_address.is_some() {
        return Err(SimConfigError::NoAddressOfItsOwn {
            device: name.to_string(),
            setting: "own_address",
            why: "a stream device is the end that waits, so it binds \
                  the address the device configuration gives it",
        });
    }

    // A datagram device that is asked waits too: tcspecial speaks first,
    // sending its trigger to the address the device configuration gives, so
    // the device binds that and answers whoever asked.
    if datagram
        && !crate::graph::interface::speaks_first(true, triggered)
        && settings.own_address.is_some()
    {
        return Err(SimConfigError::NoAddressOfItsOwn {
            device: name.to_string(),
            setting: "own_address",
            why: "a triggered device is the end that waits: tcspecial \
                  sends its trigger to the address the device \
                  configuration gives, so it binds that address",
        });
    }

    // And a device whose node says where it sends from sends from there: the
    // vehicle reads nothing else, so a simulated device told another address
    // here would be a device the vehicle turned away. Said once, in the
    // tcspecial configuration, which is the file both ends read it from.
    if sends_from.is_some() && settings.own_address.is_some() {
        return Err(SimConfigError::NoAddressOfItsOwn {
            device: name.to_string(),
            setting: "own_address",
            why: "its node in the tcspecial configuration states \
                  sends_from, which is where it sends from and the one \
                  address the vehicle reads it from",
        });
    }

    // And neither end may be the other. Two sockets cannot be one, and a
    // device told to bind its handler's address would fail at the bind with
    // nothing to say about which file was wrong.
    if named_by_a_path {
        if settings.own_address.as_deref() == Some(network.address.as_str()) {
            return Err(SimConfigError::OneSocketForBothEnds {
                device: name.to_string(),
                what: network.address.clone(),
            });
        }
    } else if let Some(said) = settings.own_address.as_deref() {
        let (host, port) = own_end(name, said, false)?;
        if port == Some(network.port)
            && one_host(&host) == one_host(&network.address)
        {
            return Err(SimConfigError::OneSocketForBothEnds {
                device: name.to_string(),
                what: format!("{}:{}", network.address, network.port),
            });
        }
    }

    Ok(())
}

/// Reads where a simulated device binds its own end, as its
/// `own_address` states it.
///
/// For a UDP device, the host and the port together, `host:port`, as every
/// address is written; the host alone for any port it is given; and
/// `0.0.0.0:<port>` for that port on any interface. For a Unix datagram
/// device, a path, which has no port.
///
/// # Arguments
///
/// * `device`  - The device's name, for the message.
/// * `said`    - Its `own_address`.
/// * `by_path` - Whether its socket is named by a path.
///
/// # Returns
///
/// The host or path, and the port, `None` for any.
///
/// # Errors
///
/// [`SimConfigError::BadOwnAddress`] for a port that is not a port.
fn own_end(
    device: &str,
    said: &str,
    by_path: bool,
) -> Result<(String, Option<u16>), SimConfigError> {
    let said = said.trim();
    if by_path {
        return Ok((said.to_string(), None));
    }
    // A host alone: an address, IPv4 or IPv6 in brackets or not, or a name,
    // which has no colon.
    let bare = said.trim_start_matches('[').trim_end_matches(']');
    if bare.parse::<tcsos::net::IpAddr>().is_ok() || !said.contains(':') {
        return Ok((bare.to_string(), None));
    }
    let at = crate::types::sender_of("own_address", said).map_err(|why| {
        SimConfigError::BadOwnAddress {
            device: device.to_string(),
            why,
        }
    })?;
    let host = at.address.trim_start_matches('[').trim_end_matches(']');
    Ok((host.to_string(), (at.port != 0).then_some(at.port)))
}

/// Settings a group or a simulated device may state.
///
/// Every one is optional in the file: a device states what it does not take
/// from its group, and a group states what its devices share.
///
/// Serialised as well as read, for one test: it is how the names this struct
/// has are asked for, so that a setting added here and not to [`SETTINGS`] is
/// found rather than being a field no window offers.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct SimSettings {
    /// Whether the device is simulated: `true` for tcs-sim to simulate it,
    /// `false` for the real device.
    ///
    /// Required of every simulated device, from itself or from its group
    /// and never from both: see [`SimConfigFile::simulate_of`]. Not taken over
    /// a group's by `SimSettings::over`, as every other setting is, because
    /// a device may not override its group's.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub simulate: Option<bool>,
    /// Whether the simulated device starts enabled, as though its panel's
    /// Enable button had been pressed: `enable: true` in YAML,
    /// `<enable value="true"/>` in XML. Left out, or false, it starts
    /// disabled, as every device did before this, and is enabled from its
    /// panel or by tcs-sim's `--sending`. A device's own overrides its
    /// group's.
    #[serde(default, deserialize_with = "enable_of")]
    pub enable: Option<bool>,
    // What device this is, said again. Neither of these is a setting of the
    // simulation: the device configuration decides both, and a simulator
    // file that disagreed with it would be simulating something else. They
    // are stated here so that the disagreement can be found -- the two files
    // are joined by name alone, and a name is exactly what a device set
    // copied from another one keeps.
    /// What kind of device this is, in the device configuration's own word
    /// for it: network, device-file, serial, i2c, spi and so on.
    ///
    /// Not a setting a file writes beside the others: it is the type the
    /// device is written under, set by [`crate::sim_handler`] as the file is
    /// read, and a group has none.
    #[serde(skip)]
    pub dh_type: Option<String>,
    /// The maker and part a device's entry is written under, as the
    /// configuration writes its node: see [`crate::graph::PartOf`]. Set by
    /// [`crate::sim_handler`] as the file is read, as `dh_type` is, and
    /// never a group's.
    #[serde(skip)]
    pub part: Option<crate::graph::PartOf>,
    /// Which transport, for a network device, and refused for every other
    /// kind.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub protocol: Option<String>,
    /// The terminal of the physical model this simulated device is joined to,
    /// as the component's name and the terminal's: `zone.temperature`.
    ///
    /// What makes a simulated device a part of the vehicle rather than a
    /// source of noise. Joined to an output, it reports it -- a sensor
    /// sends what the zone's temperature is, in the encoding the device
    /// configuration says its readings are in -- and joined to an input, it
    /// drives it: what the vehicle writes to a heater switches the heater.
    /// Which it is, is the terminal's direction, which the model's component
    /// type fixes: see [`crate::node::physical::terminal`].
    ///
    /// Three sensors joined to one zone report one temperature, each in its
    /// own encoding, which is what lets a configuration's voting be
    /// exercised: nothing else in a simulator makes two devices agree.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub connects: Option<String>,
    /// How far the place a reporting simulated device is on sits from what its
    /// terminal says, in the terminal's unit: `"+0.2 K"`. A body warmed in one
    /// place is not one temperature throughout. Unstated is none.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub offset: Option<String>,
    /// A sensor's random error on each reading: the standard deviation of
    /// the normally distributed noise its electronics add, in its
    /// terminal's unit, as a part's datasheet gives it. Unstated is none.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub noise: Option<String>,
    /// A sensor's calibration: the most it reads off by, in its terminal's
    /// unit, as a datasheet's accuracy gives it. A fixed error is drawn once
    /// a run, as a normal one with a third of this as its standard deviation
    /// and never past it, so that sensors of one zone disagree steadily as
    /// real ones do. Unstated is none.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub accuracy: Option<String>,
    /// How far a sensor's error wanders, slowly: the standard deviation, in
    /// its terminal's unit, of an error drawn back towards nought with
    /// `drift_time` as its time constant. Unstated is none.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub drift: Option<String>,
    /// How slowly a sensor's drift wanders, as a length of time. Required
    /// with `drift` and refused without it.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub drift_time: Option<String>,
    /// A sensor's own time constant, as a length of time: a sensor is a
    /// small body of its own, and follows what it is on that much behind.
    /// Unstated is none.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub lag: Option<String>,
    /// The resistance of the shunt a simulated current monitor measures
    /// across, with its unit: `"2 mohm"` or `"0.002 ohm"`. Required of a
    /// chip whose part has it, such as an INA226, and refused of any other
    /// device: see `crate::node::chip::Part::settings`.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub shunt: Option<String>,
    // The socket the simulated device binds for itself.
    //
    // Not where the device is -- the tcspecial configuration file says that,
    // and the simulator takes it from there -- but the other end of the same
    // link: where this device answers from, which nothing else states at
    // all.
    /// The address the simulated device binds for itself, and the path for a
    /// Unix datagram socket.
    ///
    /// Only the kinds where the device has an address of its own to bind: a
    /// datagram device reaches out to a handler that is waiting, so its own
    /// address is its own business and is otherwise whatever the system gives
    /// it. A stream device is the end that waits, so it binds the address
    /// the device configuration already gives, and stating another here
    /// would be two answers to where it is.
    ///
    /// Absent is what every simulator file asked for before this existed: any
    /// interface, and a port the system chooses.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub own_address: Option<String>,

    /// How long between packets, as a length of time: `1 s`, `500 ms`.
    ///
    /// Every length of time in a configuration is written this way -- see
    /// `crate::graph::parse_interval` -- and this was `packet_interval_ms`, a
    /// bare number of milliseconds. Kept as written and read where it is
    /// resolved, as the graph's attributes are.
    ///
    /// Or [`CONTINUOUS`], for a device driven as fast as it can be: the one
    /// thing a length of time cannot say, nought being no interval at all.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub packet_interval: Option<String>,
    /// How long between the segments of one packet, [`CONTINUOUS`] included.
    /// Defaults to the packet interval.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub segment_interval: Option<String>,
    /// How often tcs-sim reads what the kernel says nothing of, as a length
    /// of time: the lines of a `gpio-sim` chip that the vehicle drives, 20 ms
    /// unless this says, and the registers of a device on `i2c-stub`, every
    /// packet interval, or 10 ms for one that sends nothing. Refused for
    /// anything else: see `how_polled`.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub polling_interval: Option<String>,
    /// Bytes in one segment. Defaults to the whole packet, which is the packet
    /// size the device configuration gives the data handler.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub segment_size: Option<u32>,

    // What the device does wrong, which is the whole reason a simulator is
    // better than the hardware for some of what it is used for. None of this
    // has any business in a device configuration: a tcspecial configuration
    // describing a device that drops packets would be describing hardware
    // nobody would fly. Every one of them is off when it is absent, so a file
    // that says nothing about faults describes a device that works.
    /// Packets in a hundred that are not sent at all.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub drop_percent: Option<u32>,
    /// Packets in a hundred that go out with a byte of them altered.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub corrupt_percent: Option<u32>,
    /// Packets in a hundred that go out short of their packet size.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub truncate_percent: Option<u32>,
    /// How much later than it should a packet may be, as a length of time.
    ///
    /// Late and never early: a packet sent before the interval the file asked
    /// for would be the simulator disobeying its own configuration. For a
    /// device that answers requests this is the delay before an answer
    /// rather than an addition to an interval, there being no interval.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub jitter: Option<String>,
    /// Packets after which the device stops sending, while staying
    /// connected.
    ///
    /// A device that has gone quiet without going away, which is what a
    /// wedged instrument looks like from the handler's end and is harder to
    /// notice than one that has closed.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub silent_after: Option<u64>,
    /// Packets after which the device closes the link.
    ///
    /// Only for the kinds that have a connection to close.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub close_after: Option<u64>,
    /// Requests in a hundred that a triggered device does not answer.
    ///
    /// What exercises a handler's own waiting: a trigger sent and nothing
    /// returned is the case a response timeout exists for.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub ignore_trigger_percent: Option<u32>,
    /// The voltage it runs from, a value output of the physical model:
    /// `battery.voltage`. Experimental and provisional: see
    /// [`crate::node::physical::provisional`].
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub powered_by: Option<String>,
    /// The least voltage it runs on: `"22 V"`. Below it, it is silent.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub min_voltage: Option<String>,
    /// The thermal mass it is at, whose temperature is its own:
    /// `bus.interior`. Experimental and provisional.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub at: Option<String>,
    /// The coldest it works at: `"233.15 K"`. Below it, it is silent.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub min_temp: Option<String>,
    /// The warmest it works at: `"358.15 K"`. Above it, it is silent.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub max_temp: Option<String>,
}

/// Which of the settings that make a device depend on the model it states:
/// the experimental and provisional ones, which `--provisional-physical`
/// allows.
///
/// # Arguments
///
/// * `settings` - Its settings, laid over its group's.
///
/// # Returns
///
/// Each it states, by name, in the order a file is described in.
fn depends_stated(
    settings: &SimSettings,
) -> impl Iterator<Item = &'static str> {
    [
        ("powered_by", settings.powered_by.is_some()),
        ("min_voltage", settings.min_voltage.is_some()),
        ("at", settings.at.is_some()),
        ("min_temp", settings.min_temp.is_some()),
        ("max_temp", settings.max_temp.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, stated)| stated.then_some(name))
}

/// Reads what a simulated device needs of the physical model to work:
/// `powered_by` and `min_voltage`, which come together, and `at` with
/// `min_temp`, `max_temp` or both.
///
/// # Arguments
///
/// * `device`   - The device's name, for what is wrong.
/// * `settings` - Its settings, laid over its group's.
/// * `model`    - The file's physical model, if it has one.
///
/// # Returns
///
/// What it needs; nothing for a device stating none of them.
///
/// # Errors
///
/// One of the pair without the other; `at` with no range, or a range with
/// no `at`; a range the wrong way round; a supply that is not a voltage
/// output, or an `at` that is not a thermal mass; any of them in a file with
/// no model, or without `--provisional-physical`.
fn depends_of(
    device: &str,
    settings: &SimSettings,
    model: Option<&Model>,
) -> Result<Depends, SimConfigError> {
    use crate::node::physical::{provisional, Resolution};
    let bad = |why: String| SimConfigError::BadAttachment {
        device: device.to_string(),
        why,
    };
    let Some(first) = depends_stated(settings).next() else {
        return Ok(Depends::default());
    };
    if !provisional::allowed() {
        return Err(bad(provisional::refused(&format!("a device's {first}"))));
    }
    let Some(model) = model else {
        return Err(bad(format!(
            "{first} names what the device needs of the physical model, and \
             this file has none: write one under world: physical:"
        )));
    };
    let supply = match (&settings.powered_by, &settings.min_voltage) {
        (None, None) => None,
        (Some(said), Some(least)) => {
            let at = At::parse("powered_by", said).map_err(bad)?;
            let (_, terminal) = model.find(&at).map_err(bad)?;
            if (terminal.direction, terminal.kind)
                != (Direction::Out, Kind::Value(crate::unit::Unit::Volt))
            {
                return Err(bad(format!(
                    "powered_by: {at} is not a voltage the model gives out: \
                     name one such as battery.voltage"
                )));
            }
            let least =
                quantity("min_voltage", least, Some("V")).map_err(bad)?;
            Some((at, least))
        }
        (Some(_), None) => {
            return Err(bad("powered_by names what the device runs from, \
                            and min_voltage, the least it runs on, is not \
                            stated"
                .to_string()))
        }
        (None, Some(_)) => {
            return Err(bad("min_voltage is the least the device runs on, \
                            and powered_by, what it runs from, is not stated"
                .to_string()))
        }
    };
    let range = |what: &str, said: &Option<String>| {
        said.as_deref()
            .map(|said| quantity(what, said, Some("K")).map_err(bad))
            .transpose()
    };
    let (least, most) = (
        range("min_temp", &settings.min_temp)?,
        range("max_temp", &settings.max_temp)?,
    );
    let ranged = least.is_some() || most.is_some();
    let temperature = match (settings.at.as_deref(), ranged) {
        (None, false) => None,
        (None, true) => {
            return Err(bad("min_temp and max_temp are the range the device \
                            works in, and at, the thermal mass whose \
                            temperature is its own, is not stated"
                .to_string()))
        }
        (Some(mass), false) => {
            return Err(bad(format!(
                "at: {mass} says where the device is, and it states no \
                 min_temp or max_temp for that to govern"
            )))
        }
        (Some(mass), true) => {
            let mass = mass.trim();
            let found = model.components.iter().find(|c| c.name == mass);
            if !matches!(
                found.map(|c| &c.what),
                Some(Resolution::ThermalMass(_))
            ) {
                return Err(bad(format!(
                    "at: {mass} is not a thermal_mass of the physical model, \
                     and at names the one the device is on"
                )));
            }
            let least = least.unwrap_or(f64::NEG_INFINITY);
            let most = most.unwrap_or(f64::INFINITY);
            if least >= most {
                return Err(bad(format!(
                    "min_temp, {least} K, is not below max_temp, {most} K"
                )));
            }
            let at = At {
                component: mass.to_string(),
                terminal: "temperature".to_string(),
            };
            Some((at, least, most))
        }
    };
    Ok(Depends {
        supply,
        temperature,
    })
}

/// A setting written empty is a setting not stated.
///
/// `packet_interval_ms: ""` and no `packet_interval_ms` at all mean the same
/// thing here, which is the rule the editor states for every field it offers:
/// absent and empty are one thing to the checking, and a cleared field is not
/// an answer. It matters for the files written as forms -- every setting of
/// every device, empty until somebody fills it in -- by hand, or by the
/// editor before it wrote only what holds a value: a form that nothing could
/// load would be a file written to be rejected.
///
/// The value is taken as the text a file wrote, number or string alike, and
/// parsed from that: see [`crate::Scalar`]. A value that is not empty and not
/// what the setting takes is refused here, as it was before.
///
/// # Arguments
///
/// * `d` - The deserializer the setting is read from.
///
/// # Returns
///
/// The setting's value, or `None` where it is absent or empty.
///
/// # Errors
///
/// `d`'s error, or one naming the text if it does not parse as a `T`.
pub(crate) fn blank_is_unstated<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    let said = Option::<crate::Scalar>::deserialize(d)?;
    let Some(said) = said else { return Ok(None) };
    let text = said.as_str();
    if text.is_empty() {
        return Ok(None);
    }

    // The value in the message, which the parse error alone does not carry:
    // "invalid digit found in string" says nothing about which string, and a
    // file has fourteen settings it could have been.
    text.parse::<T>().map(Some).map_err(|e| {
        serde::de::Error::custom(format!("\"{text}\" cannot be read here: {e}"))
    })
}

/// Reads `enable`, which YAML writes as a scalar, `enable: true`, and XML as
/// an element with the value in an attribute, `<enable value="true"/>`.
///
/// One setting in two spellings, as every setting is: the XML reader hands
/// an attribute over as a field named with an `@`, so the element arrives as
/// a map of one. An element with the value as its text, `<enable>true
/// </enable>`, is taken too, being what every other setting is written as.
///
/// # Arguments
///
/// * `d` - The deserializer, at the setting.
///
/// # Returns
///
/// Whether the device starts enabled; `None` for a setting left out or
/// blank.
///
/// # Errors
///
/// A message for a value that is neither `true` nor `false`, saying what
/// to write.
fn enable_of<'de, D>(d: D) -> Result<Option<bool>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Said {
        Valued {
            #[serde(rename = "@value")]
            value: crate::Scalar,
        },
        Plain(crate::Scalar),
    }
    let Some(said) = Option::<Said>::deserialize(d)? else {
        return Ok(None);
    };
    let text = match &said {
        Said::Valued { value } | Said::Plain(value) => value.as_str(),
    };
    match text.trim() {
        "" => Ok(None),
        "true" => Ok(Some(true)),
        "false" => Ok(Some(false)),
        other => Err(serde::de::Error::custom(format!(
            "enable is \"{other}\", which is neither true nor false: write \
             enable: true, or <enable value=\"true\"/> in XML, for a device \
             that starts enabled, and leave it out for one that does not"
        ))),
    }
}

/// Reads a list of node names written as one text, separated by commas:
/// `fore,aft`.
///
/// # Arguments
///
/// * `d` - The deserializer, at the text.
///
/// # Returns
///
/// The names, in the order written; none for a value left out or blank.
///
/// # Errors
///
/// An error naming the text if a name between its commas is blank, or a
/// name is written twice: neither is a list of nodes anybody meant.
fn node_names<'de, D>(d: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let said = Option::<crate::Scalar>::deserialize(d)?;
    let Some(said) = said else {
        return Ok(Vec::new());
    };
    let text = said.as_str().trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = Vec::new();
    for name in text.split(',').map(str::trim) {
        if name.is_empty() {
            return Err(serde::de::Error::custom(format!(
                "\"{text}\": a blank name between its commas, and each is \
                 the name of a node"
            )));
        }
        if names.iter().any(|named| named == name) {
            return Err(serde::de::Error::custom(format!(
                "\"{text}\": {name} is named twice"
            )));
        }
        names.push(name.to_string());
    }
    Ok(names)
}

/// Every setting a group or a simulated device may state, by the name a file
/// writes.
///
/// The one list of them. The simulator reads a file into [`SimSettings`] and
/// the editor builds a window from this, so a setting added to the struct and
/// not to this list is one nobody can type -- which the test below is what
/// stops.
///
/// In the order the manual introduces them: what the device is, where it
/// answers from, how fast it sends, what it does wrong, and what it is
/// attached to. A device's type is not among them: it is the type the
/// device is written under.
pub const SETTINGS: &[&str] = &[
    "simulate",
    "enable",
    "protocol",
    "own_address",
    "packet_interval",
    "segment_interval",
    "polling_interval",
    "segment_size",
    "drop_percent",
    "corrupt_percent",
    "truncate_percent",
    "jitter",
    "silent_after",
    "close_after",
    "ignore_trigger_percent",
    "connects",
    "offset",
    "noise",
    "accuracy",
    "drift",
    "drift_time",
    "lag",
    "shunt",
    "powered_by",
    "min_voltage",
    "at",
    "min_temp",
    "max_temp",
];

impl SimSettings {
    /// This settings' values, falling back to `base` for whatever it does not
    /// state. Used to lay a simulated device over the group it names.
    ///
    /// # Arguments
    ///
    /// * `base` - The group's settings.
    ///
    /// # Returns
    ///
    /// The settings laid over `base`.
    fn over(&self, base: &SimSettings) -> SimSettings {
        SimSettings {
            // From one of the two and never both, which is checked where
            // it is asked: see `SimConfigFile::simulate_of`.
            simulate: self.simulate.or(base.simulate),
            enable: self.enable.or(base.enable),
            dh_type: self.dh_type.clone().or_else(|| base.dh_type.clone()),
            part: self.part.clone(),
            protocol: self.protocol.clone().or_else(|| base.protocol.clone()),
            own_address: self
                .own_address
                .clone()
                .or_else(|| base.own_address.clone()),
            // A group may join every device in it to one terminal, which
            // is what a trio of sensors read together is: the group says
            // the terminal once and the three entries say nothing.
            connects: self.connects.clone().or_else(|| base.connects.clone()),
            offset: self.offset.clone().or_else(|| base.offset.clone()),
            noise: self.noise.clone().or_else(|| base.noise.clone()),
            accuracy: self.accuracy.clone().or_else(|| base.accuracy.clone()),
            drift: self.drift.clone().or_else(|| base.drift.clone()),
            drift_time: self
                .drift_time
                .clone()
                .or_else(|| base.drift_time.clone()),
            lag: self.lag.clone().or_else(|| base.lag.clone()),
            shunt: self.shunt.clone().or_else(|| base.shunt.clone()),
            packet_interval: self
                .packet_interval
                .clone()
                .or_else(|| base.packet_interval.clone()),
            segment_interval: self
                .segment_interval
                .clone()
                .or_else(|| base.segment_interval.clone()),
            polling_interval: self
                .polling_interval
                .clone()
                .or_else(|| base.polling_interval.clone()),
            segment_size: self.segment_size.or(base.segment_size),
            drop_percent: self.drop_percent.or(base.drop_percent),
            corrupt_percent: self.corrupt_percent.or(base.corrupt_percent),
            truncate_percent: self.truncate_percent.or(base.truncate_percent),
            jitter: self.jitter.clone().or_else(|| base.jitter.clone()),
            silent_after: self.silent_after.or(base.silent_after),
            close_after: self.close_after.or(base.close_after),
            ignore_trigger_percent: self
                .ignore_trigger_percent
                .or(base.ignore_trigger_percent),
            powered_by: self
                .powered_by
                .clone()
                .or_else(|| base.powered_by.clone()),
            min_voltage: self
                .min_voltage
                .clone()
                .or_else(|| base.min_voltage.clone()),
            at: self.at.clone().or_else(|| base.at.clone()),
            min_temp: self.min_temp.clone().or_else(|| base.min_temp.clone()),
            max_temp: self.max_temp.clone().or_else(|| base.max_temp.clone()),
        }
    }
}

/// A named group of settings that several simulated devices share.
#[derive(Debug, Clone, Deserialize)]
pub struct SimGroup {
    /// Its name, written `group: <name>`: see [`crate::sim_handler`], which
    /// refuses one that is not there.
    #[serde(default)]
    pub name: String,
    #[serde(flatten)]
    pub settings: SimSettings,
    /// Whatever the file wrote here that is not a setting.
    ///
    /// Kept by name rather than discarded so that it can be reported. A
    /// misspelled setting is otherwise the worst kind of silence: the file
    /// says what was wanted, nothing complains, and the run does something
    /// else -- a device asked to drop a tenth of its packets drops none, and
    /// looks exactly like one that was never asked.
    #[serde(flatten)]
    pub unknown: BTreeMap<String, IgnoredAny>,
}

/// One simulated device: the data handler it simulates, the group it takes its
/// settings from, and whatever it states for itself.
#[derive(Debug, Clone, Deserialize)]
pub struct SimDevice {
    /// Name of the data handler this device simulates, written `device:
    /// <name>`: see [`crate::sim_handler`], which refuses one that is not
    /// there.
    #[serde(default)]
    pub name: String,
    /// Name of the group supplying settings this device does not state.
    #[serde(default)]
    pub group: Option<String>,
    /// Which configuration the device is one of, where the file is
    /// shared by several configurations simulated together: the
    /// configuration file's name without its extension, `lander-a`. A
    /// reader of the file with one configuration takes the devices of no
    /// other's: see [`SimConfigFile::for_configuration`]. Unstated, the
    /// device is any configuration's that has it, as in a file used by
    /// one configuration, or by several with the same devices.
    #[serde(default)]
    pub configuration: Option<String>,
    #[serde(flatten)]
    pub settings: SimSettings,
    /// Whatever the file wrote here that is not a setting; see
    /// [`SimGroup::unknown`].
    #[serde(flatten)]
    pub unknown: BTreeMap<String, IgnoredAny>,
}

/// The name a configuration goes by in a simulator file it shares: its
/// file's name without its extension.
///
/// # Arguments
///
/// * `path` - The configuration file.
///
/// # Returns
///
/// The name: `lander-a` for `examples/lander-a/lander-a.ytcs`.
pub fn configuration_name(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A simulator configuration file, as it reads: see [`crate::sim_handler`],
/// whose tree this is.
#[derive(Debug, Clone)]
pub struct SimConfigFile {
    /// What the file says it is for.
    pub description: Option<String>,
    /// What the run's programs -- tcspecial, tcs-sim, tcs-moc and the
    /// ground's -- are told of the run: its simulation mode. Unstated is
    /// the flight setting, `none`. See [`SimTcspecial`].
    pub tcspecial: Option<SimTcspecial>,
    /// What tcs-sim itself is configured with: where it answers whether it is
    /// ready. Optional as the file parses, so that the editor and tcs-verify
    /// read a file without one, and required by everything that uses it --
    /// tcs-sim to start, and a harness to wait: see [`SimConfigFile::ready`].
    pub tcs_sim: Option<SimTcsSim>,
    /// Bit errors on the link to the ground, for a test of a ground station
    /// or a vehicle against a link that loses packets: simulated by the
    /// ground -- tcs-moc, lander-station, `tcs-relay` -- and refused there
    /// in a flight run; tcspecial never reads it. Unstated is a link that
    /// loses nothing. See [`SimGateway`].
    pub gateway: Option<SimGateway>,
    /// The groups of settings, in name order.
    pub simulated_device_groups: Vec<SimGroup>,
    /// The world the devices are joined to: the vehicle's physical model, its
    /// components and the connections between them, which the simulated
    /// devices measure and act on, and the ambient temperature its zones'
    /// surroundings are about. Unstated is a set whose simulated devices are
    /// joined to nothing.
    ///
    /// The model is not a device. It is what the devices are joined by:
    /// the sensors report a zone's temperature and the heaters warm it, so
    /// what the vehicle reads is a consequence of what it drove. See
    /// [`crate::node::physical`].
    pub world: Option<WorldSection>,
    /// The simulated devices, of every type, in name order.
    pub simulated_devices: Vec<SimDevice>,
    /// What the editor arranged: where each physical component was drawn.
    ///
    /// Here, and not in a configuration's own `tcs-cfge` section, because the
    /// physical is this file's: two configurations that share one simulator
    /// file share its world, and should be shown one drawing of it. Last in
    /// the file for the reason a configuration's is, being about a screen
    /// and not the vehicle. See [`SimTcsCfge`].
    pub tcs_cfge: Option<SimTcsCfge>,
}

/// The simulator file's `tcspecial` section: what every program of a run
/// is told of it.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SimTcspecial {
    /// The run's simulation mode, `none`, `some` or `all`: see
    /// [`crate::simulate`]. Unstated, or blank, is `none`, the flight
    /// setting.
    #[serde(default, deserialize_with = "simulation_mode")]
    pub simulate: Option<Mode>,
}

impl SimConfigFile {
    /// The run's simulation mode, as the file's `tcspecial` section states
    /// it.
    ///
    /// # Returns
    ///
    /// The mode; [`Mode::None`], the flight setting, where the file states
    /// none.
    pub fn mode(&self) -> Mode {
        self.tcspecial
            .and_then(|section| section.simulate)
            .unwrap_or(Mode::None)
    }
}

/// Reads a simulation mode: `none`, `some`, `all`, or nothing.
///
/// # Arguments
///
/// * `d` - The deserializer, at the setting.
///
/// # Returns
///
/// The mode; `None` for a setting left out or blank.
///
/// # Errors
///
/// A message for any other word, naming the three modes.
fn simulation_mode<'de, D>(d: D) -> Result<Option<Mode>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let said = Option::<crate::Scalar>::deserialize(d)?;
    let Some(said) = said else { return Ok(None) };
    let text = said.as_str();
    if text.is_empty() {
        return Ok(None);
    }
    Mode::from_name(text).map(Some).ok_or_else(|| {
        serde::de::Error::custom(format!(
            "simulate: {text} is not a simulation mode: give one of {}, or \
             nothing for none, the flight setting",
            Mode::NAMES.join(", ")
        ))
    })
}

/// The simulator file's `tcs-cfge` section.
///
/// A component named here and nowhere else is a position left behind by a
/// component somebody deleted: kept rather than refused, as a
/// configuration's are, because it says nothing about the vehicle and the
/// editor writes the section again from the components it has. A component
/// named nowhere here is laid out by the editor, down the Physical pane by
/// name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimTcsCfge {
    /// Where each component was drawn, by name, written as a
    /// configuration's nodes are: `- { node: zone, x: -160, y: 34 }`.
    pub nodes: Vec<crate::graph::Placed>,
    /// Which subdiagram's page each component is drawn on, by the
    /// subdiagram's name: `thermostat-common: [zone]`. A component named
    /// under none is drawn on the top page.
    ///
    /// A list beside `nodes` rather than a key in each of its entries, whose
    /// shape is a configuration's own `tcs-cfge` section's and read by the one
    /// reader of both: a page is something only a component has.
    pub pages: std::collections::BTreeMap<String, Vec<String>>,
}

/// The simulator file's `tcs-sim` section.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SimTcsSim {
    /// The UDP address, as `address:port`, at which tcs-sim answers whether it
    /// has made its simulated devices: see `crate::ready`.
    pub ready: String,
    /// The thermostat nodes of the configuration tcs-sim simulates, in the
    /// order written, none if the file states none: tcs-sim then reads the
    /// sensors that feed each and switches the heaters each drives itself, with
    /// each node's setpoint and band, so that a zone's loop closes with no
    /// tcspecial running. A file writes them under `thermostat`, one name or
    /// several separated by commas, as a vehicle of several zones, or a staged
    /// thermostat, has several thermostat nodes.
    ///
    /// Unstated for a run with tcspecial, whose own thermostats would
    /// otherwise be switching the same heaters.
    #[serde(default, rename = "thermostat", deserialize_with = "node_names")]
    pub thermostats: Vec<String>,
    /// What the simulation's random numbers start from, so that a run's
    /// noise can be had again. Unstated is a seed of tcs-sim's choosing,
    /// which it reports as it starts.
    #[serde(default, deserialize_with = "blank_is_unstated")]
    pub seed: Option<u64>,
}

/// The simulator file's `gateway` section: bit errors on the link to the
/// ground.
///
/// Every packet that crosses the link, up or down, is lost whole with the
/// chance that at least one of its bits flips: `1 - (1 - p)^bits` for a
/// packet of `bits` bits at `bit_error_rate` `p`. The ground applies it, as
/// simulation of its own, under `simulate: some` or `all`: see
/// `tcsmoc::loss`, and "Simulation Done by the Ground" in
/// `docs/tcspecial-design.rst`.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SimGateway {
    /// Flips per bit, from 0 to 1. Unstated, or blank, is none.
    #[serde(default, deserialize_with = "probability")]
    pub bit_error_rate: Option<f64>,
    /// What the bit errors' random numbers start from: unstated, or blank,
    /// is [`DEFAULT_BIT_ERROR_SEED`], so that a run's losses can be had again
    /// packet for packet without saying how; a number is that number; and
    /// `random` is a seed drawn from a source of randomness, which tcspecial
    /// reports as it starts. See [`GatewaySeed`].
    #[serde(default, deserialize_with = "gateway_seed")]
    pub seed: Option<GatewaySeed>,
}

/// The seed the bit errors start from where the simulator file states none:
/// every such run loses the same packets.
pub const DEFAULT_BIT_ERROR_SEED: u64 = 1;

/// What the simulator file says the bit errors' seed is, where it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewaySeed {
    /// This number.
    Given(u64),
    /// One drawn from a source of randomness as tcspecial starts: `random`.
    Random,
}

impl GatewaySeed {
    /// The word a file writes for a seed drawn from a source of randomness.
    pub const RANDOM: &'static str = "random";
}

impl std::fmt::Display for GatewaySeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GatewaySeed::Given(seed) => write!(f, "{seed}"),
            GatewaySeed::Random => f.write_str(GatewaySeed::RANDOM),
        }
    }
}

/// Reads the bit errors' seed: a number, `random`, or nothing.
///
/// # Arguments
///
/// * `d` - The deserializer, at the setting.
///
/// # Returns
///
/// The seed; `None` for a setting left out or blank, which is
/// [`DEFAULT_BIT_ERROR_SEED`].
///
/// # Errors
///
/// A message for a value that is neither a number nor `random`, saying what
/// to write.
fn gateway_seed<'de, D>(d: D) -> Result<Option<GatewaySeed>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let said = Option::<crate::Scalar>::deserialize(d)?;
    let Some(said) = said else { return Ok(None) };
    let text = said.as_str();
    if text.is_empty() {
        return Ok(None);
    }
    if text == GatewaySeed::RANDOM {
        return Ok(Some(GatewaySeed::Random));
    }
    text.parse()
        .map(|seed| Some(GatewaySeed::Given(seed)))
        .map_err(|_| {
            serde::de::Error::custom(format!(
                "a seed of \"{text}\" is neither a number nor random: give a \
             whole number from 0 up, random for one drawn from a source of \
             randomness, or nothing for the default, \
             {DEFAULT_BIT_ERROR_SEED}"
            ))
        })
}

/// Reads a probability: a number from 0 to 1, or nothing.
///
/// # Arguments
///
/// * `d` - The deserializer, at the setting.
///
/// # Returns
///
/// The number; `None` for a setting left out or blank.
///
/// # Errors
///
/// A message for a value that is not a number from 0 to 1, saying what to
/// write.
fn probability<'de, D>(d: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let said: Option<f64> = blank_is_unstated(d)?;
    match said {
        Some(p) if !(0.0..=1.0).contains(&p) => {
            Err(serde::de::Error::custom(format!(
                "a bit error rate of {p} is not a probability: give flips \
                 per bit from 0 to 1, such as 1e-6"
            )))
        }
        said => Ok(said),
    }
}

/// What a device is to the physical model.
#[derive(Debug, Clone, PartialEq)]
pub enum Attached {
    /// It reports this output, a value in this unit, from a place this far
    /// from what the output says, with these errors.
    Reports {
        at: At,
        unit: crate::unit::Unit,
        offset: f64,
        sensor: SensorErrors,
    },
    /// It reports this output, a decision, as the text `1` or `0`: at
    /// once when it changes, and again every packet interval.
    Signals { at: At },
    /// It drives this input to what the vehicle sends it: a decision, or a
    /// value in the input's unit.
    Drives { at: At, kind: Kind },
    /// It pulls each of a GPIO device's lines, in the order its node names
    /// them, to one of these decision outputs: a line sensing a heater,
    /// pulled high while the heater is heating.
    Pulls { at: Vec<At> },
    /// It sends this output's records, a few whole ones to a packet, round
    /// and round until they are quenched: a lander's sky.
    Streams { at: At },
    /// It reports this output, a value of one of the types a link carries,
    /// in that type's encoding: at once when it changes, and again every
    /// packet interval. A control's: see
    /// [`crate::node::physical::typed`].
    Sends {
        at: At,
        basic: crate::link_type::Basic,
    },
    /// It is a chip that measures each of these value outputs, by the name
    /// its part gives the measurement, in the output's unit: an INA226's
    /// `bus_voltage` and `current`.
    Measures {
        at: Vec<(String, At, crate::unit::Unit)>,
    },
    /// It is an event device whose axes, in the order its node names them,
    /// are each this ratio output, from minus one to one, scaled to the
    /// axis's range: a joystick's `x` and `y`. See `axed`, which checks it.
    Axes { at: Vec<At> },
}

/// What a device simulated as a chip is, beyond what it is joined to.
#[derive(Debug, Clone, PartialEq)]
pub struct ChipSim {
    /// Its maker and part.
    pub part: crate::graph::PartOf,
    /// The resistance of its shunt, in ohms, for a part that has one.
    pub shunt: Option<f64>,
}

/// A `connects` written as a mapping, a terminal for each thing a chip
/// measures, as the device holds it: `bus_voltage=battery.voltage,
/// current=load.current`, in the order written. The readers make it of
/// the mapping, and [`measured_of`] takes it apart.
///
/// # Arguments
///
/// * `pairs` - Each measurement and the terminal it is joined to.
///
/// # Returns
///
/// The text.
///
/// # Errors
///
/// A message for an empty mapping, a measurement named twice, or a name
/// or a terminal that is empty or holds a comma, an `=` or a space.
pub fn measured_text(pairs: &[(String, String)]) -> Result<String, String> {
    if pairs.is_empty() {
        return Err("connects is an empty mapping: name the terminal each \
                    measurement is joined to, such as { bus_voltage: \
                    battery.voltage, current: load.current }"
            .to_string());
    }
    let mut said = Vec::new();
    for (at, (measured, terminal)) in pairs.iter().enumerate() {
        let (measured, terminal) = (measured.trim(), terminal.trim());
        if pairs[..at].iter().any(|(m, _)| m.trim() == measured) {
            return Err(format!(
                "connects names {measured} twice: join it to one terminal"
            ));
        }
        for word in [measured, terminal] {
            if word.is_empty()
                || word
                    .contains(|c: char| c.is_whitespace() || ",=".contains(c))
            {
                return Err(format!(
                    "connects: {measured:?} joined to {terminal:?} is not a \
                     measurement and a terminal: write each as a word, such \
                     as bus_voltage: battery.voltage"
                ));
            }
        }
        said.push(format!("{measured}={terminal}"));
    }
    Ok(said.join(", "))
}

/// A `connects` written as a mapping, taken apart: see [`measured_text`].
///
/// # Arguments
///
/// * `said` - What `connects` holds.
///
/// # Returns
///
/// Each measurement and its terminal, in order, or `None` where `connects`
/// names terminals alone.
pub fn measured_of(said: &str) -> Option<Vec<(&str, &str)>> {
    if !said.contains('=') {
        return None;
    }
    Some(
        terminals_of(said)
            .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
            .map(|(measured, at)| (measured.trim(), at.trim()))
            .collect(),
    )
}

/// The terminals a simulated device's `connects` names: one, or one for each
/// line of a GPIO device, separated by commas.
///
/// # Arguments
///
/// * `said` - What `connects` says.
///
/// # Returns
///
/// Each terminal as written, trimmed.
pub fn terminals_of(said: &str) -> impl Iterator<Item = &str> {
    said.split(',').map(str::trim)
}

/// What a simulated device is to the physical model, now that its node is
/// known.
///
/// A GPIO device that watches lines is the one simulated device with several
/// places to be: each of its lines is pulled to a decision, in the order its
/// node names the lines, so a line sensing a heater reads what the heater is
/// doing. One terminal and one line is that too, so it is pulled rather than
/// signalled. A list of terminals anywhere else, or a count that is not the
/// lines', is refused: a line nothing pulls, or a decision no line reads, is a
/// sensor wired to nothing.
///
/// # Arguments
///
/// * `device`   - The device's name, for the complaint.
/// * `attached` - What [`SimConfig::attachment`] made of its `connects`.
/// * `endpoint` - Its node's endpoint.
///
/// # Returns
///
/// What it is to the model.
///
/// # Errors
///
/// [`SimConfigError::BadAttachment`] for a list of terminals on a device
/// that is not lines being watched, or one whose count is not the lines'.
fn lined(
    device: &str,
    attached: Option<Attached>,
    endpoint: &EndpointConfig,
) -> Result<Option<Attached>, SimConfigError> {
    let bad = |why: String| SimConfigError::BadAttachment {
        device: device.to_string(),
        why,
    };
    let watched = match endpoint {
        EndpointConfig::Gpio(gpio) if !gpio.inputs.is_empty() => {
            Some(gpio.inputs.len())
        }
        _ => None,
    };
    match (attached, watched) {
        (Some(Attached::Signals { at }), Some(_)) => {
            lined(device, Some(Attached::Pulls { at: vec![at] }), endpoint)
        }
        (Some(Attached::Pulls { at }), Some(lines)) => {
            if at.len() != lines {
                return Err(bad(format!(
                    "connects names {} terminals and the node watches {lines} \
                     lines: name one decision for each line, in the order \
                     the node's lines are",
                    at.len()
                )));
            }
            Ok(Some(Attached::Pulls { at }))
        }
        (Some(Attached::Pulls { .. }), None) => Err(bad(
            "connects names several terminals, which only a GPIO device \
             watching lines may, one for each line: name one terminal"
                .to_string(),
        )),
        (Some(Attached::Measures { .. }), Some(_)) => Err(bad(
            "a GPIO device's watched lines are pulled to decisions, and \
             connects names measurements, which only a chip has: connect \
             each line to a decision output, such as heater_1.heating"
                .to_string(),
        )),
        (
            Some(
                Attached::Reports { at, .. }
                | Attached::Drives { at, .. }
                | Attached::Streams { at }
                | Attached::Sends { at, .. },
            ),
            Some(_),
        ) => Err(bad(format!(
            "a GPIO device's watched lines are pulled to decisions, and \
                 {at} is not a decision output: connect each line to one, \
                 such as heater_1.heating"
        ))),
        (attached, _) => Ok(attached),
    }
}

/// What a simulated event device is to the physical model, now that its
/// node's axes are known.
///
/// Each axis is joined to a ratio output, from minus one to one, which is
/// scaled to the axis's range: `connects` maps each axis, by its Linux
/// name, to its terminal, `{ ABS_X: joystick_3_4.x, ABS_Y: joystick_3_4.y }`,
/// and a device of one axis may name its one terminal alone. Every axis is
/// joined, each once, and all to one component, which is the one event
/// device tcs-sim makes for every device that reads it. A sensor's errors
/// are refused: an event device reports where the stick is. Any other
/// device is left as it was, and refused a mapping of axes by `chipped`.
///
/// # Arguments
///
/// * `device`   - The device's name, for the complaint.
/// * `attached` - What [`SimConfig::attachment`] made of its `connects`.
/// * `endpoint` - Its node's endpoint.
///
/// # Returns
///
/// [`Attached::Axes`] for an event device joined to the model; what it was
/// given otherwise.
///
/// # Errors
///
/// [`SimConfigError::BadAttachment`] for each of the above.
fn axed(
    device: &str,
    attached: Option<Attached>,
    endpoint: &EndpointConfig,
) -> Result<Option<Attached>, SimConfigError> {
    use crate::node::device::evdev::axis_code;
    let EndpointConfig::Evdev(evdev) = endpoint else {
        return Ok(attached);
    };
    let bad = |why: String| SimConfigError::BadAttachment {
        device: device.to_string(),
        why,
    };
    let names: Vec<&str> = evdev.axes.iter().map(|a| a.name()).collect();
    let mapping = || {
        names
            .iter()
            .map(|name| format!("{name}: ..."))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let ratio = |name: &str, at: &At, unit: crate::unit::Unit| {
        if unit == crate::unit::Unit::Ratio {
            return Ok(());
        }
        Err(bad(format!(
            "connects joins {name} to {at}, which is in {}: an axis is a \
             ratio from minus one to one, scaled to its range, such as a \
             joystick's x",
            unit.symbol()
        )))
    };
    let at = match attached {
        None => return Ok(None),
        Some(Attached::Reports {
            at,
            unit,
            offset,
            sensor,
        }) => {
            if names.len() != 1 {
                return Err(bad(format!(
                    "connects names one terminal, and the node reads {} \
                     axes: join each to its own, connects: {{ {} }}",
                    names.len(),
                    mapping()
                )));
            }
            if offset != 0.0 || sensor != SensorErrors::default() {
                return Err(bad(
                    "an event device reports where its stick is, and gets \
                     nothing wrong: take out offset, noise, accuracy, \
                     drift, drift_time and lag"
                        .to_string(),
                ));
            }
            ratio(names[0], &at, unit)?;
            vec![at]
        }
        Some(Attached::Measures { at: joined }) => {
            let mut at: Vec<Option<At>> = vec![None; names.len()];
            for (name, one, unit) in joined {
                let Some(place) = axis_code(&name).and_then(|code| {
                    evdev.axes.iter().position(|a| a.code == code)
                }) else {
                    return Err(bad(format!(
                        "connects joins {name}, and the node reads {}",
                        names.join(" and ")
                    )));
                };
                ratio(&name, &one, unit)?;
                at[place] = Some(one);
            }
            let mut joined = Vec::with_capacity(at.len());
            for (name, one) in names.iter().zip(at) {
                let Some(one) = one else {
                    return Err(bad(format!(
                        "the node reads {name}, and connects joins it to \
                         nothing: join it to a ratio output, such as a \
                         joystick's x"
                    )));
                };
                joined.push(one);
            }
            joined
        }
        Some(other) => {
            return Err(bad(format!(
                "an event device's axes are each joined to a ratio output, \
                 and connects joins it as {}: connects: {{ {} }}",
                match other {
                    Attached::Signals { .. } => "a decision",
                    Attached::Drives { .. } => "something it drives",
                    Attached::Pulls { .. } => "a GPIO device's lines",
                    Attached::Streams { .. } => "a stream of records",
                    Attached::Sends { .. } => "a control's value",
                    _ => "something else",
                },
                mapping()
            )))
        }
    };
    if let Some(other) = at.iter().find(|one| one.component != at[0].component)
    {
        return Err(bad(format!(
            "connects joins axes to {} and to {}: tcs-sim makes one event \
             device for each component, so join every axis to one",
            at[0].component, other.component
        )));
    }
    Ok(Some(Attached::Axes { at }))
}

/// What a simulated device is as a chip, now that its node is known.
///
/// A register-mapped I2C device is simulated as its part, which tcs-sim
/// must have a model of: one under a part it has none of, an `unk-` part
/// among them, is refused, told which it can simulate, since there is
/// nothing to answer as. Its `connects` joins each thing the part
/// measures, and nothing else, to a terminal in the measurement's unit, and
/// it gives each of the part's settings. A device that is not one gives
/// neither a measurement nor a chip's setting.
///
/// # Arguments
///
/// * `device`   - The device's name, for the complaint.
/// * `attached` - What it is joined to.
/// * `settings` - Its settings, laid over its group's.
/// * `dh`       - Its node.
///
/// # Returns
///
/// What it is as a chip, or `None` for a device that is not one.
///
/// # Errors
///
/// [`SimConfigError::BadAttachment`] for each of the above.
fn chipped(
    device: &str,
    attached: Option<&Attached>,
    settings: &SimSettings,
    dh: &DHConfig,
) -> Result<Option<ChipSim>, SimConfigError> {
    use crate::node::chip;
    let bad = |why: String| SimConfigError::BadAttachment {
        device: device.to_string(),
        why,
    };
    let mapped = matches!(
        &dh.endpoint,
        EndpointConfig::I2c(bus) if bus.register_mapped()
    );
    let part = dh.part.as_ref();
    let known = part
        .and_then(|p| chip::known(&p.manufacturer, &p.part))
        .filter(|known| !known.measures.is_empty());
    let (Some(part), Some(known), true) = (part, known, mapped) else {
        if mapped {
            let under = part.map_or("no part".to_string(), |p| {
                format!("{} {}", p.manufacturer, p.part)
            });
            return Err(bad(format!(
                "its node is read register by register, under {under}, and \
                 tcs-sim simulates such a device as its part, which it has \
                 no model of: it can simulate {}",
                chip::simulated_chips()
            )));
        }
        if let Some(Attached::Measures { .. }) = attached {
            return Err(bad(
                "connects names measurements, which only a device \
                 simulated as a chip has: name the one terminal it reports \
                 or drives"
                    .to_string(),
            ));
        }
        if settings.shunt.is_some() {
            return Err(bad(
                "shunt is a current monitor's, and this device is not one \
                 tcs-sim simulates as a chip: take it out"
                    .to_string(),
            ));
        }
        return Ok(None);
    };
    let named = |m: &chip::Measured| m.name;
    let wanted: Vec<&str> = known.measures.iter().map(named).collect();
    let Some(Attached::Measures { at }) = attached else {
        return Err(bad(format!(
            "the {} measures {}: join each to a terminal, connects: {{ {} }}",
            known.number,
            wanted.join(" and "),
            wanted
                .iter()
                .map(|m| format!("{m}: ..."))
                .collect::<Vec<_>>()
                .join(", ")
        )));
    };
    for (name, one, unit) in at {
        let Some(measured) = known.measures.iter().find(|m| m.name == name)
        else {
            return Err(bad(format!(
                "connects joins {name}, and the {} measures {}",
                known.number,
                wanted.join(" and ")
            )));
        };
        if *unit != measured.unit {
            return Err(bad(format!(
                "connects joins {name} to {one}, which is in {}, and the \
                 {}'s {name} is in {}",
                unit.symbol(),
                known.number,
                measured.unit.symbol()
            )));
        }
    }
    if let Some(left) = wanted
        .iter()
        .find(|m| !at.iter().any(|(name, ..)| name == *m))
    {
        return Err(bad(format!(
            "the {} measures {left}, and connects joins it to nothing: join \
             it to a terminal",
            known.number
        )));
    }
    let shunt = match (&settings.shunt, known.settings.contains(&"shunt")) {
        (Some(said), true) => Some(resistance_of(said).map_err(bad)?),
        (None, true) => {
            return Err(bad(format!(
                "the {} measures current across a shunt, and this one gives \
                 none: give its resistance, such as shunt: \"2 mohm\"",
                known.number
            )))
        }
        (Some(_), false) => {
            return Err(bad(format!(
                "the {} has no shunt: take shunt out",
                known.number
            )))
        }
        (None, false) => None,
    };
    Ok(Some(ChipSim {
        part: part.clone(),
        shunt,
    }))
}

/// Reads a resistance: ohms, `"0.002 ohm"`, or milliohms, `"2 mohm"`.
///
/// # Arguments
///
/// * `said` - The resistance, with its unit.
///
/// # Returns
///
/// It, in ohms.
///
/// # Errors
///
/// A message for one that is not a number with one of those units, or is
/// not more than nought.
fn resistance_of(said: &str) -> Result<f64, String> {
    let ohms = match said.trim().strip_suffix("mohm") {
        Some(_) => quantity("shunt", said, Some("mohm"))? / 1000.0,
        None => quantity("shunt", said, Some("ohm"))?,
    };
    if ohms.is_nan() || ohms <= 0.0 {
        return Err(format!(
            "shunt: \"{said}\" is not more than nought, and a shunt's \
             resistance is"
        ));
    }
    Ok(ohms)
}

/// Whether a simulated device may be joined to this terminal of a component.
///
/// What `lined` holds a file to, put as the editor asks it when a line is
/// drawn between a device and a component: a device watching GPIO lines
/// is pulled to decisions, so only a decision output; any other may report
/// a value, signal a decision or drive an input.
///
/// # Arguments
///
/// * `watches_lines` - Whether the device is a GPIO node watching lines,
///                     rather than driving them.
/// * `terminal`      - The terminal.
///
/// # Returns
///
/// Whether the two may be joined.
pub fn may_join(
    watches_lines: bool,
    terminal: &crate::node::physical::terminal::Terminal,
) -> bool {
    !watches_lines
        || (terminal.direction == Direction::Out
            && terminal.kind == Kind::Decision)
}

/// What a sensor gets wrong, as a datasheet would say it, in the unit of
/// what it reports.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SensorErrors {
    /// The standard deviation of the noise on each reading.
    pub noise: f64,
    /// The most its fixed calibration error may be.
    pub accuracy: f64,
    /// Its slow drift.
    pub drift: Wander,
    /// Its own time constant; zero follows the body at once.
    pub lag: Duration,
}

/// How often the lines of a `gpio-sim` chip that the vehicle drives are read,
/// where the simulator file does not say: far quicker than any decision a
/// vehicle makes about a heater, and slow enough to cost nothing.
pub const GPIO_POLLING_INTERVAL: Duration = Duration::from_millis(20);

/// How often the registers of a device on `i2c-stub` that sends nothing are
/// read, where the simulator file does not say: soon after the vehicle
/// writes one, as its panel shows it.
pub const I2C_POLLING_INTERVAL: Duration = Duration::from_millis(10);

/// Settles how often what nothing announces is read: the lines of a
/// `gpio-sim` chip that the vehicle drives, and the registers of a device on
/// `i2c-stub`, the kernel saying nothing when either changes. tcs-sim is
/// told of everything else it simulates.
///
/// # Arguments
///
/// * `device`          - The simulated device's name, for the complaint.
/// * `dh`              - Its data handler.
/// * `is_chip`         - Whether it is simulated as its part, register by
///                       register.
/// * `packet_interval` - Its packet interval; nought where it has none.
/// * `stated`          - The polling interval the simulator file states.
///
/// # Returns
///
/// The interval; `None` where nothing is polled, or where the packet
/// interval says how often.
///
/// # Errors
///
/// [`SimConfigError::NothingPolled`] where one is stated and would govern
/// nothing, saying why.
fn how_polled(
    device: &str,
    dh: &DHConfig,
    is_chip: bool,
    packet_interval: Duration,
    stated: Option<Duration>,
) -> Result<Option<Duration>, SimConfigError> {
    // How often where the file does not say, or why it may not.
    let polled = match &dh.endpoint {
        EndpointConfig::Gpio(_) if !dh.driven => {
            Err("tcs-sim moves its lines, and the vehicle only reads them")
        }
        EndpointConfig::Gpio(_)
        | EndpointConfig::I2c(_)
        | EndpointConfig::I2cTmass(_)
            if dh.sim_address.is_some() =>
        {
            Err("its node gives a sim_address, so what the vehicle sends \
                 arrives there")
        }
        EndpointConfig::Gpio(_) => Ok(Some(GPIO_POLLING_INTERVAL)),
        // One that sends nothing has no packet interval to be read by.
        EndpointConfig::I2c(_) | EndpointConfig::I2cTmass(_)
            if packet_interval.is_zero() =>
        {
            Ok(Some(I2C_POLLING_INTERVAL))
        }
        EndpointConfig::I2c(_) | EndpointConfig::I2cTmass(_) if is_chip => {
            Err("the registers of a part it simulates are read and written \
                 every packet_interval")
        }
        EndpointConfig::I2c(_) | EndpointConfig::I2cTmass(_) => Ok(None),
        _ => Err(
            "only the lines of a gpio-sim chip that the vehicle drives, \
                  and the registers of a device on i2c-stub, are",
        ),
    };
    match (polled, stated) {
        (Err(why), Some(_)) => Err(SimConfigError::NothingPolled {
            device: device.to_string(),
            why,
        }),
        (Err(_), None) => Ok(None),
        (Ok(otherwise), stated) => Ok(stated.or(otherwise)),
    }
}

/// What simulating one data handler takes, with every value settled.
///
/// This is what a [`SimConfigFile`] and a device configuration produce
/// together: no optional values are left, because a device that reached this
/// point has a rate and a segmentation whether its own entry stated them, its
/// group stated them, or they follow from the handler's packet size.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSim {
    /// Milliseconds between packets, for a device that sends on its own.
    ///
    /// Zero for a triggered device, which sends when it is asked and at no
    /// rate of its own: there is nothing for an interval to mean, which is
    /// why stating one in this file for such a device is an error rather
    /// than a setting that happens not to be used.
    pub packet_interval: Duration,
    pub segment_interval: Duration,
    /// How often what nothing announces is read, the lines of a chip that
    /// the vehicle drives or the registers of a device on `i2c-stub`; `None`
    /// where nothing is, or where every packet interval is how often.
    pub polling_interval: Option<Duration>,
    pub segment_size: u32,
    /// Whether this device answers requests rather than sending on its own,
    /// which the device configuration decides and this file may not.
    pub triggered: bool,
    /// What this device does wrong. All zero for one that works.
    pub faults: Faults,
    /// The address the simulated device binds for itself, where the file
    /// states one: a host for a UDP device and a path for a Unix datagram
    /// one. `None` is any interface, or a path beside the handler's.
    pub own_address: Option<String>,
    /// The port it binds, where the file states one. `None` is whichever the
    /// system gives.
    pub own_port: Option<u16>,
    /// What this device is to the physical model, where it is joined to
    /// it.
    pub attached: Option<Attached>,
    /// What it is as a chip, for a register-mapped device tcs-sim
    /// simulates as its part: see `chipped`.
    pub chip: Option<ChipSim>,
    /// Whether it starts enabled: see [`SimSettings::enable`].
    pub enabled: bool,
    /// What it needs of the physical model to run: see [`Depends`].
    pub depends: Depends,
}

/// What a simulated device needs of the physical model to work: enough
/// voltage, and a temperature in its range. Outside either it is silent,
/// as a part browned out or too hot or cold is. Experimental and
/// provisional: see "Devices the model can stop" in
/// `docs/tcs-sim-design.rst`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Depends {
    /// The voltage it runs from, and the least it runs on, in volts.
    pub supply: Option<(At, f64)>,
    /// The temperature of the mass it is at, and the coldest and warmest
    /// it works at, in kelvin: minus and plus infinity where unstated.
    pub temperature: Option<(At, f64, f64)>,
}

/// The ways a simulated device is asked to misbehave.
///
/// Zero is off throughout, so the default is a device that works: a file
/// that says nothing about faults gets none, which is what every simulator
/// configuration written before these existed asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Faults {
    pub drop_percent: u32,
    pub corrupt_percent: u32,
    pub truncate_percent: u32,
    pub jitter: Duration,
    pub silent_after: u64,
    pub close_after: u64,
    pub ignore_trigger_percent: u32,
}

impl Faults {
    /// Whether anything at all is being injected, which is worth one line of
    /// log when a device starts: a run whose device was dropping a tenth of
    /// its packets should not have to be guessed at afterwards.
    pub fn any(&self) -> bool {
        *self != Faults::default()
    }
}

/// What a simulator file with a `thermal_mass` section is told: where the
/// masses are written now.
pub const MOVED_THERMAL_MASS: &str = "a simulator file no longer declares \
    thermal masses: they are the vehicle's physical, and are written in its \
    world section, made of parts: a thermal_mass for each mass and a heater \
    for each heater, listed under world: physical: components: and joined \
    under world: physical: connections:, with the temperature a mass's \
    surroundings were as the world's ambient_temp, as \
    examples/thermostat-common/thermostat-sim.yaml writes them";

impl SimConfigFile {
    /// The file as one configuration of those sharing it reads it: every
    /// device that names another configuration, by its `configuration`,
    /// left out.
    ///
    /// What a reader with one configuration -- tcs-verify, tcs-moc, tcs-sim
    /// given one -- reads a shared file as, so that the other
    /// configurations' devices are not taken for devices of this one that
    /// it lacks.
    ///
    /// # Arguments
    ///
    /// * `name` - The configuration's name: its file's name without its
    ///            extension, as [`configuration_name`] gives it.
    ///
    /// # Returns
    ///
    /// The file, with this configuration's devices and those that name no
    /// configuration.
    pub fn for_configuration(&self, name: &str) -> SimConfigFile {
        let mut file = self.clone();
        file.simulated_devices.retain(|device| {
            device
                .configuration
                .as_deref()
                .is_none_or(|said| said == name)
        });
        file
    }

    /// Read a simulator configuration file.
    ///
    /// # Arguments
    ///
    /// * `path` - The simulator file.
    ///
    /// # Returns
    ///
    /// The file, with its physical model.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` where the file cannot be named for its language
    /// or read, and what [`SimConfigFile::parse`] refuses.
    pub fn load<P: AsRef<Path>>(path: P) -> TcsResult<Self> {
        let path = path.as_ref();
        let format = ConfigFormat::from_data_path(path).ok_or_else(|| {
            TcsError::Config(format!(
                "{}: a simulator file is named .yaml, .yml or .xml, and this \
                 is none of those",
                path.display()
            ))
        })?;
        let text = crate::encoding::read_text(path, format)?;
        SimConfigFile::parse(&text, format)
    }

    /// Reads a simulator file from its text.
    ///
    /// # Arguments
    ///
    /// * `text`   - The file's text.
    /// * `format` - What it is written in.
    ///
    /// # Returns
    ///
    /// The file.
    ///
    /// # Errors
    ///
    /// A file in a shape it had before -- its devices not grouped by type,
    /// or its physical model in a file of its own -- or with a section by its
    /// old name, at its line, and whatever the reader refuses: see
    /// [`crate::sim_handler`], which refuses a `thermal_mass` section with
    /// [`MOVED_THERMAL_MASS`].
    pub fn parse(text: &str, format: ConfigFormat) -> TcsResult<Self> {
        if let Some(why) = Self::superseded(text, format) {
            return Err(TcsError::Config(why));
        }
        crate::sim_handler::parse(format, text)
    }

    /// What is wrong with a simulator file's text written as simulator
    /// files once were, if anything: in a shape it had before, or with a
    /// section by its old name. Each is refused by its line and told what
    /// to write now; whatever reads a simulator file asks this first,
    /// [`SimConfigFile::parse`] and libtcsmoc-c's readers alike.
    ///
    /// # Arguments
    ///
    /// * `text`   - The file's text.
    /// * `format` - What it is written in.
    ///
    /// # Returns
    ///
    /// The refusal, or `None` for a file written as files are now.
    pub fn superseded(text: &str, format: ConfigFormat) -> Option<String> {
        crate::sim_reshaped::sim_refused(text, format)
    }

    /// Where tcs-sim answers whether it is ready: the `tcs-sim` section's
    /// `ready`, as a UDP address.
    ///
    /// Required, and with no default, so that the harness and the simulator
    /// read it from the one place and cannot each assume a different one.
    ///
    /// # Returns
    ///
    /// The address tcs-sim answers at.
    ///
    /// # Errors
    ///
    /// A message if there is no `tcs-sim` section, or its `ready` is not an
    /// `address:port`.
    pub fn ready(&self) -> Result<tcsos::net::SocketAddr, String> {
        let wanted = "the simulator file needs a tcs-sim section saying where \
                      tcs-sim answers whether it is ready, as an address:port \
                      no other run uses -- tcs-sim: \
                      { ready: \"127.0.0.1:7900\" }";
        let Some(section) = self.tcs_sim.as_ref() else {
            return Err(wanted.to_string());
        };
        let said = section.ready.trim();
        said.parse().map_err(|_| {
            format!(
                "tcs-sim.ready is \"{said}\", which is not an address:port \
                 such as 127.0.0.1:7900: give the address and port tcs-sim \
                 answers at"
            )
        })
    }

    /// The physical model this file holds, with its figures read and the
    /// simulated devices' joins to it checked.
    ///
    /// The model alone is checked by [`WorldSection::problems`]. What only this
    /// file can say is how the simulated devices join it, and these are
    /// refused here:
    ///
    /// * a component nothing is joined to -- no connection and no simulated
    ///   device -- which is arithmetic running for no reason, and likeliest a
    ///   misspelled `connects`, which is the fault it would hide;
    /// * an input driven by two simulated devices, or by one and a connection
    ///   too: each would switch it over the other, and which was in force would
    ///   depend on which was driven last;
    /// * an input that must be joined -- a heater's `on` -- and is not,
    ///   which is a part nothing can switch.
    ///
    /// # Returns
    ///
    /// The model, or `None` for a file that names none.
    ///
    /// # Errors
    ///
    /// [`SimConfigError::BadPhysical`] for the first problem.
    pub fn physical(&self) -> Result<Option<Model>, SimConfigError> {
        let Some(file) = &self.world else {
            return Ok(None);
        };
        let model = file.resolve().map_err(SimConfigError::BadPhysical)?;
        let bad = |component: &str, why: String| {
            SimConfigError::BadPhysical(PhysicalProblem::of(component, why))
        };

        // What each simulated device is joined to, where it names a terminal
        // there is: one that does not is refused with the device, by
        // `attachment`, which is the entry to point at.
        let mut driven: BTreeMap<crate::node::physical::Place, String> =
            BTreeMap::new();
        let mut joined: BTreeSet<usize> = BTreeSet::new();
        for device in &self.simulated_devices {
            let settings = self.settings_of(device);
            let Some(said) = settings.connects.as_deref() else {
                continue;
            };
            for said in terminals_of(said) {
                let Ok(at) = At::parse("connects", said) else {
                    continue;
                };
                let Ok((place, terminal)) = model.find(&at) else {
                    continue;
                };
                joined.insert(place.component);
                // Of an output a device reads as well as an input it drives:
                // a sun's overhead is read.
                if let Some(why) = model.components[place.component]
                    .what
                    .joined_wrongly(&at.terminal)
                {
                    return Err(bad(&at.component, why));
                }
                if terminal.direction != Direction::In {
                    continue;
                }
                if let Some(other) = driven.insert(place, device.name.clone()) {
                    return Err(bad(
                        &at.component,
                        format!(
                            "{other} and {} both drive {at}, and an input is \
                         driven by one",
                            device.name
                        ),
                    ));
                }
                if model.connections.iter().any(|c| c.to == place) {
                    return Err(bad(
                        &at.component,
                        format!(
                        "{} drives {at}, which a connection joins too, and an \
                         input is driven by one",
                        device.name
                    ),
                    ));
                }
            }
        }
        for connection in &model.connections {
            joined.insert(connection.from.component);
            joined.insert(connection.to.component);
            // Each end, an output having a rule of its own as well as an
            // input: a sun's overhead.
            for end in [connection.from, connection.to] {
                let at = &model.components[end.component];
                let terminal = at.what.terminals()[end.terminal].name;
                if let Some(why) = at.what.joined_wrongly(terminal) {
                    return Err(bad(&at.name, why));
                }
            }
        }

        // A thermal_link or a surface joins the masses it names by naming
        // them, as a structure's own do, and is itself joined by it: a
        // structure's panel nobody reads is still a part of its box.
        let named = |name: &str| {
            model.components.iter().position(|other| other.name == name)
        };
        for (n, component) in model.components.iter().enumerate() {
            use crate::node::physical::Resolution;
            let masses: Vec<&String> = match &component.what {
                Resolution::ThermalLink(link) => link.between.iter().collect(),
                Resolution::Surface(surface) => vec![&surface.at],
                _ => continue,
            };
            joined.insert(n);
            joined.extend(masses.into_iter().filter_map(|m| named(m)));
        }

        for (n, component) in model.components.iter().enumerate() {
            if !joined.contains(&n) {
                return Err(bad(
                    &component.name,
                    "nothing is joined to it: a component no connection and no \
                     simulated device names is a model nobody looks at, and \
                     the likeliest cause is a connects that names something \
                     else"
                        .to_string(),
                ));
            }
            for (t, terminal) in component.what.terminals().iter().enumerate() {
                let place = crate::node::physical::Place {
                    component: n,
                    terminal: t,
                };
                let joined = driven.contains_key(&place)
                    || model.connections.iter().any(|c| c.to == place);
                if terminal.required && !joined {
                    let at = format!("{}.{}", component.name, terminal.name);
                    let how = match terminal.kind {
                        Kind::Decision => format!(
                            "a {} is switched there, so connect a simulated \
                             device the vehicle drives to it with connects: \
                             {at}",
                            component.what.type_name()
                        ),
                        Kind::Value(unit) => format!(
                            "a {} has nothing to go on without it, so join \
                             an output in {} to it under connections",
                            component.what.type_name(),
                            unit.name()
                        ),
                        Kind::Records => format!(
                            "a {}'s records go nowhere without it, so \
                             connect a simulated device to it with \
                             connects: {at}",
                            component.what.type_name()
                        ),
                        Kind::Typed(basic) => format!(
                            "a {} has nothing to pass on without it, so \
                             join an output carrying {} to it under \
                             connections, or connect a simulated device \
                             the vehicle drives to it with connects: {at}",
                            component.what.type_name(),
                            basic.name()
                        ),
                        Kind::Stated => format!(
                            "a {} needs it joined",
                            component.what.type_name()
                        ),
                    };
                    return Err(bad(
                        &component.name,
                        format!("{at} is joined to nothing: {how}"),
                    ));
                }
            }
        }
        Ok(Some(model))
    }

    /// Whether `device` is simulated, from the one place it says: itself or
    /// the group it names.
    ///
    /// Neither is refused, because whether a device is simulated is not left
    /// to a default; both is refused, whether or not they agree, because a
    /// device does not override its group's `simulate` -- the group says it
    /// for every device in it, and a reader of the group has read the answer.
    ///
    /// # Arguments
    ///
    /// * `device` - The device's entry.
    ///
    /// # Returns
    ///
    /// Whether it is simulated.
    ///
    /// # Errors
    ///
    /// [`SimConfigError::SimulateTwice`] if it and its group both say,
    /// [`SimConfigError::UnknownGroup`] if it names a group not declared, and
    /// [`SimConfigError::SimulateUnstated`] if neither says.
    pub fn simulate_of(
        &self,
        device: &SimDevice,
    ) -> Result<bool, SimConfigError> {
        let group = device.group.as_ref().and_then(|name| {
            self.simulated_device_groups
                .iter()
                .find(|group| &group.name == name)
        });
        match (device.settings.simulate, group) {
            (Some(_), Some(group)) if group.settings.simulate.is_some() => {
                Err(SimConfigError::SimulateTwice {
                    device: device.name.clone(),
                    group: group.name.clone(),
                })
            }
            (Some(simulate), _) => Ok(simulate),
            // A group that is not there is that mistake, and not a second
            // one about simulate: one mistake, one problem.
            (None, None) if device.group.is_some() => {
                Err(SimConfigError::UnknownGroup {
                    device: device.name.clone(),
                    group: device.group.clone().unwrap_or_default(),
                })
            }
            (None, Some(group)) => group.settings.simulate.ok_or_else(|| {
                SimConfigError::SimulateUnstated {
                    device: device.name.clone(),
                }
            }),
            (None, None) => Err(SimConfigError::SimulateUnstated {
                device: device.name.clone(),
            }),
        }
    }

    /// Whether the device called `name` is one this file has tcs-sim stand
    /// in for: named, with `simulate` true. A device whose `simulate` is
    /// missing or stated twice is not, the problem being reported where the
    /// file is checked.
    pub fn simulates(&self, name: &str) -> bool {
        self.simulated_devices.iter().any(|device| {
            device.name == name && self.simulate_of(device) == Ok(true)
        })
    }

    /// The terminal of the physical model the device called `name` is
    /// joined to, where it is joined to one, so that a ground station
    /// showing what the device sent can say it as the simulator does:
    /// see `crate::node::physical::terminal::Terminal::said`.
    ///
    /// # Arguments
    ///
    /// * `name` - The device's name.
    ///
    /// # Returns
    ///
    /// The terminal; or `None` for a device this file does not name, one
    /// joined to nothing or to several terminals (a GPIO device's lines),
    /// and a file whose model does not resolve, which is reported where the
    /// file is checked.
    pub fn terminal_joined(&self, name: &str) -> Option<Terminal> {
        let device = self.simulated_devices.iter().find(|p| p.name == name)?;
        let connects = self.settings_of(device).connects?;
        let mut terminals = terminals_of(&connects);
        let (Some(only), None) = (terminals.next(), terminals.next()) else {
            return None;
        };
        let at = At::parse("connects", only).ok()?;
        let model = self.physical().ok()??;
        model.find(&at).ok().map(|(_, terminal)| terminal)
    }

    /// What the simulated devices use of the experimental and provisional
    /// parts of the model, by device, in the file's order: the settings
    /// that make one depend on its power or its temperature.
    ///
    /// # Returns
    ///
    /// Each device that uses one, by name, with what it uses, in words.
    pub fn provisional(&self) -> Vec<(String, Vec<String>)> {
        self.simulated_devices
            .iter()
            .map(|device| {
                let settings = self.settings_of(device);
                let used = depends_stated(&settings)
                    .map(|name| format!("a device's {name}"))
                    .collect();
                (device.name.clone(), used)
            })
            .filter(|(_, used): &(String, Vec<String>)| !used.is_empty())
            .collect()
    }

    /// One device's settings laid over its group's, where it names one.
    ///
    /// # Arguments
    ///
    /// * `device` - The device's entry.
    ///
    /// # Returns
    ///
    /// Its settings, laid over its group's where it names a declared one.
    pub fn settings_of(&self, device: &SimDevice) -> SimSettings {
        match device.group.as_ref().and_then(|name| {
            self.simulated_device_groups
                .iter()
                .find(|g| &g.name == name)
        }) {
            Some(group) => device.settings.over(&group.settings),
            None => device.settings.clone(),
        }
    }

    /// What this device is to the physical model, or what is wrong with
    /// what it says.
    ///
    /// # Arguments
    ///
    /// * `device`   - The device's name, for the complaint.
    /// * `settings` - Its settings, laid over its group's.
    /// * `model`    - The physical model, if the file has one.
    ///
    /// # Returns
    ///
    /// Whether it reports a value, signals a decision or drives an input,
    /// and which, or `None` if it is joined to nothing.
    ///
    /// # Errors
    ///
    /// [`SimConfigError::BadAttachment`] if it connects to a terminal with
    /// no model named, or to one the model has not; or states a sensor's
    /// errors in another unit than its terminal's, or where it drives, reports
    /// a decision, or connects to nothing.
    fn attachment(
        &self,
        device: &str,
        settings: &SimSettings,
        model: Option<&Model>,
    ) -> Result<Option<Attached>, SimConfigError> {
        let bad = |why: String| SimConfigError::BadAttachment {
            device: device.to_string(),
            why,
        };
        let errors = [
            ("offset", &settings.offset),
            ("noise", &settings.noise),
            ("accuracy", &settings.accuracy),
            ("drift", &settings.drift),
            ("drift_time", &settings.drift_time),
            ("lag", &settings.lag),
        ];

        let Some(said) = settings.connects.as_deref() else {
            if let Some((what, _)) = errors.iter().find(|(_, s)| s.is_some()) {
                return Err(bad(format!(
                    "{what} says what a simulated device gets wrong about \
                     the terminal it reports, and this one connects to none"
                )));
            }
            return Ok(None);
        };
        let Some(model) = model else {
            return Err(bad(format!(
                "connects: {said}, and this file has no physical model for it \
                 to be in: write one under world: physical:"
            )));
        };
        // A terminal for each thing a chip measures, each a value output:
        // whether they are its part's measurements is `chipped`'s question,
        // which knows its node.
        if let Some(measured) = measured_of(said) {
            if let Some((what, _)) = errors.iter().find(|(_, s)| s.is_some()) {
                return Err(bad(format!(
                    "{what} says what a sensor gets wrong about the one \
                     terminal it reports, and connects names a terminal for \
                     each thing a chip measures, which the chip's own \
                     arithmetic reads"
                )));
            }
            let mut at = Vec::with_capacity(measured.len());
            for (name, terminal) in measured {
                let one = At::parse("connects", terminal).map_err(bad)?;
                let (_, found) = model.find(&one).map_err(bad)?;
                let Kind::Value(unit) = found.kind else {
                    return Err(bad(format!(
                        "connects joins {name} to {one}, which is not a \
                         value: a chip measures a value output"
                    )));
                };
                if found.direction != Direction::Out {
                    return Err(bad(format!(
                        "connects joins {name} to {one}, which is an input: \
                         a chip measures a value output"
                    )));
                }
                at.push((name.to_string(), one, unit));
            }
            return Ok(Some(Attached::Measures { at }));
        }
        // Several terminals, one for each of a GPIO device's lines, each a
        // decision the line is pulled to: whether the device has that many
        // lines is `lined`'s question, which knows its node.
        let listed: Vec<&str> = terminals_of(said).collect();
        if listed.len() > 1 {
            if let Some((what, _)) = errors.iter().find(|(_, s)| s.is_some()) {
                return Err(bad(format!(
                    "{what} says what a sensor gets wrong about a value, and \
                     connects: {said} names lines' decisions, which are on or \
                     off"
                )));
            }
            let mut at = Vec::with_capacity(listed.len());
            for said in listed {
                let one = At::parse("connects", said).map_err(bad)?;
                let (_, terminal) = model.find(&one).map_err(bad)?;
                if (terminal.direction, terminal.kind)
                    != (Direction::Out, Kind::Decision)
                {
                    return Err(bad(format!(
                        "connects names a terminal for each line, and each \
                         line is pulled to a decision: {one} is not a \
                         decision output -- name one such as heater_1.heating"
                    )));
                }
                at.push(one);
            }
            return Ok(Some(Attached::Pulls { at }));
        }
        let at = At::parse("connects", said).map_err(bad)?;
        let (_, terminal) = model.find(&at).map_err(bad)?;
        // A control's or a display's terminal is on a side of the graph: a
        // simulated device reads what goes towards the ground, on the world
        // side, and drives what the vehicle sends back, on the moc side.
        // See `crate::node::physical::terminal::Side`.
        let wanted = match terminal.direction {
            Direction::Out => Side::World,
            Direction::In => Side::Moc,
        };
        if terminal.side.is_some_and(|side| side != wanted) {
            return Err(bad(format!(
                "connects joins this device to {at}, which is on {}: a \
                 simulated device reads a world-side output, such as a \
                 switch's world-out, and drives a moc-side input, such as a \
                 display's moc-in",
                terminal.side.map_or("", Side::describe)
            )));
        }

        match (terminal.direction, terminal.kind) {
            (Direction::Out, Kind::Value(unit)) => {
                let symbol = Some(unit.symbol());
                let sensor = SensorErrors {
                    noise: size_of("noise", &settings.noise, symbol)
                        .map_err(bad)?,
                    accuracy: size_of("accuracy", &settings.accuracy, symbol)
                        .map_err(bad)?,
                    drift: wander_of(
                        "drift",
                        "drift_time",
                        &settings.drift,
                        &settings.drift_time,
                        symbol,
                    )
                    .map_err(bad)?,
                    lag: match &settings.lag {
                        None => Duration::ZERO,
                        Some(said) => time_of("lag", said).map_err(bad)?,
                    },
                };
                let offset = match &settings.offset {
                    None => 0.0,
                    Some(said) => {
                        quantity("offset", said, symbol).map_err(bad)?
                    }
                };
                Ok(Some(Attached::Reports {
                    at,
                    unit,
                    offset,
                    sensor,
                }))
            }
            (Direction::In, kind) => {
                if let Some((what, _)) =
                    errors.iter().find(|(_, s)| s.is_some())
                {
                    return Err(bad(format!(
                        "{what} says what a simulated device gets wrong \
                         about the terminal it reports, and this one drives \
                         {at}"
                    )));
                }
                Ok(Some(Attached::Drives { at, kind }))
            }
            (Direction::Out, Kind::Decision) => {
                if let Some((what, _)) =
                    errors.iter().find(|(_, s)| s.is_some())
                {
                    return Err(bad(format!(
                        "{what} says what a sensor gets wrong about a value, \
                         and {at} is a decision, which is on or off"
                    )));
                }
                Ok(Some(Attached::Signals { at }))
            }
            (Direction::Out, Kind::Records) => {
                if let Some((what, _)) =
                    errors.iter().find(|(_, s)| s.is_some())
                {
                    return Err(bad(format!(
                        "{what} says what a sensor gets wrong about a value, \
                         and {at} is records, which are sent as they are"
                    )));
                }
                Ok(Some(Attached::Streams { at }))
            }
            (Direction::Out, Kind::Typed(basic)) => {
                if let Some((what, _)) =
                    errors.iter().find(|(_, s)| s.is_some())
                {
                    return Err(bad(format!(
                        "{what} says what a sensor gets wrong about a \
                         measurement, and {at} is a control's {}, which is \
                         sent as a person set it",
                        basic.name()
                    )));
                }
                Ok(Some(Attached::Sends { at, basic }))
            }
            // A component's own terminals are always of the type it states:
            // see `Resolution::terminals`.
            (Direction::Out, Kind::Stated) => Err(bad(format!(
                "{at} carries a type its component has not stated"
            ))),
        }
    }

    /// Settle every data handler's simulation settings.
    ///
    /// The handlers come from the tcspecial configuration file and this file
    /// adds to them, so the result has one entry per handler, in the order the
    /// tcspecial configuration gave them. Both directions of the join are
    /// checked: a handler nothing simulates is as much an error as a simulated
    /// device naming no handler.
    ///
    /// # Arguments
    ///
    /// * `handlers` - The data handlers of the tcspecial configuration.
    ///
    /// # Returns
    ///
    /// Each handler's settled simulation settings, in their order.
    ///
    /// # Errors
    ///
    /// The first problem [`Self::problems`] would report.
    pub fn resolve(
        &self,
        handlers: &[DHConfig],
    ) -> Result<Vec<ResolvedSim>, SimConfigError> {
        let (resolved, problems) = self.check(handlers);
        if let Some(problem) = problems.into_iter().next() {
            return Err(problem);
        }
        // And the model, with how the simulated devices join it, which a
        // reader checking the file is told at the model's own lines: see
        // [`Self::physical`].
        self.physical()?;
        Ok(resolved)
    }

    /// Every handler's settled settings, with the model's own check and how the
    /// simulated devices join it left out: what [`Self::resolve`] gives, for a
    /// reader that reports those at the model's lines and still wants to ask
    /// more of each device.
    ///
    /// # Arguments
    ///
    /// * `handlers` - The data handlers of the tcspecial configuration.
    ///
    /// # Returns
    ///
    /// Each handler's settings, in their order, or `None` where any
    /// device's do not settle.
    pub fn settled(&self, handlers: &[DHConfig]) -> Option<Vec<ResolvedSim>> {
        let (resolved, problems) = self.check(handlers);
        problems.is_empty().then_some(resolved)
    }

    /// Everything wrong with this file against those handlers.
    ///
    /// The same rules [`Self::resolve`] asks, asked for all of their answers
    /// rather than the first: for a reader checking a file rather than a
    /// program running one. See [`crate::verify`].
    pub fn problems(&self, handlers: &[DHConfig]) -> Vec<SimConfigError> {
        self.check(handlers).1
    }

    /// Every handler's settled simulation settings, and everything wrong.
    ///
    /// The settings are the ones that settled, so a file with a problem still
    /// yields the devices that have none.
    ///
    /// # Arguments
    ///
    /// * `handlers` - The data handlers of the tcspecial configuration.
    ///
    /// # Returns
    ///
    /// The settings of every handler that settled, and every problem found.
    fn check(
        &self,
        handlers: &[DHConfig],
    ) -> (Vec<ResolvedSim>, Vec<SimConfigError>) {
        let names: Vec<&str> =
            handlers.iter().map(|dh| dh.name.0.as_str()).collect();
        let mut problems: Vec<SimConfigError> = Vec::new();
        let (groups, devices) = self.entries(&names, &mut problems);
        // The model as it stands alone, for the simulated devices to be joined
        // to. One that does not read is reported by `physical`, at its own
        // lines, and the joins to it are not judged: each would be refused as
        // naming a terminal of nothing, which is the wrong fault.
        let model = self.world.as_ref().map(WorldSection::resolve);

        // One handler at a time, because one device's settings are its own:
        // a reader is told what is wrong with each rather than what is wrong
        // with the first.
        let settle = |dh: &DHConfig| -> Result<ResolvedSim, SimConfigError> {
            let device = devices.get(dh.name.0.as_str()).ok_or_else(|| {
                SimConfigError::Unsimulated {
                    handler: dh.name.0.clone(),
                }
            })?;

            let settings = match &device.group {
                Some(group) => {
                    let base = groups.get(group.as_str()).ok_or_else(|| {
                        SimConfigError::UnknownGroup {
                            device: device.name.clone(),
                            group: group.clone(),
                        }
                    })?;
                    device.settings.over(base)
                }
                None => device.settings.clone(),
            };

            // What device this is, before anything this entry says
            // about it is believed. The files are joined by name, and a
            // device set copied from another keeps the names -- so the
            // kind is what tells a simulator file paired with the wrong
            // tcspecial configuration from one paired with the right one.
            what_it_is(
                &device.name,
                &settings,
                &dh.endpoint,
                dh.mode.polling().is_some(),
                dh.sends_from.as_ref(),
            )?;
            // And which part it is, which a device's entry says by where
            // it is written, as its node does.
            if device.settings.part != dh.part {
                return Err(SimConfigError::PartMismatch {
                    device: device.name.clone(),
                    in_device_file: dh.part.clone(),
                    in_sim_file: device.settings.part.clone(),
                });
            }

            // And whether there is anything to be it at all.
            simulable(dh).map_err(|why| SimConfigError::CannotSimulate {
                device: device.name.clone(),
                why,
            })?;

            // Which kind of device this is was settled by the device
            // configuration, and decides whether an interval here means
            // anything. A triggered device sends when it is asked: an
            // interval for one is a setting with nothing to govern, and
            // the file that gave it has not understood which kind of
            // device it is simulating.
            let triggered = dh.mode.polling().is_some();
            // Neither interval belongs to a device that answers
            // requests: it sends when it is asked, so a rate here would
            // govern nothing, and the segments of one answer go as fast
            // as they can.
            if triggered {
                for (setting, stated) in [
                    ("packet_interval", settings.packet_interval.is_some()),
                    ("segment_interval", settings.segment_interval.is_some()),
                ] {
                    if stated {
                        return Err(
                            SimConfigError::IntervalForATriggeredDevice {
                                device: device.name.clone(),
                                setting,
                            },
                        );
                    }
                }
            }

            // A length of time, kept as one: what the simulator does
            // with these is wait, and the one grammar for a length of
            // time is `graph::parse_interval`.
            let length_of_time =
                |setting: &'static str,
                 said: &str|
                 -> Result<Duration, SimConfigError> {
                    crate::graph::parse_interval(said).map_err(|why| {
                        SimConfigError::NotAnInterval {
                            device: device.name.clone(),
                            setting,
                            why,
                        }
                    })
                };

            // How often a simulated device produces something: a length of
            // time, or `CONTINUOUS` for as fast as the device can be driven.
            let how_often =
                |setting: &'static str,
                 said: &Option<String>|
                 -> Result<Option<Duration>, SimConfigError> {
                    let Some(said) = said else { return Ok(None) };
                    let said = said.trim();
                    if said == CONTINUOUS {
                        return Ok(Some(Duration::ZERO));
                    }
                    length_of_time(setting, said).map(Some).map_err(|e| {
                        nought_says(
                            e,
                            &format!(
                                "a device driven as fast as it can be is \
                                 {CONTINUOUS}"
                            ),
                        )
                    })
                };

            // And how late a packet may be, which is a length of time and
            // nothing else: a device cannot be late continuously, and a
            // jitter of nought is no jitter -- which is what leaving the
            // setting out says.
            let how_late =
                |setting: &'static str,
                 said: &Option<String>|
                 -> Result<Option<Duration>, SimConfigError> {
                    let Some(said) = said else { return Ok(None) };
                    let said = said.trim();
                    if said == CONTINUOUS {
                        return Err(SimConfigError::NotAnInterval {
                            device: device.name.clone(),
                            setting,
                            why: format!(
                            "\"{CONTINUOUS}\" is how often a device sends and \
                             not how late a packet may be: leave this out for \
                             no jitter"
                        ),
                        });
                    }
                    length_of_time(setting, said).map(Some).map_err(|e| {
                        nought_says(e, "no jitter is this setting left out")
                    })
                };

            // A device that is only driven sends nothing, so it has no
            // interval either, and one stated for it governs nothing.
            if dh.driven {
                for (setting, stated) in [
                    ("packet_interval", settings.packet_interval.is_some()),
                    ("segment_interval", settings.segment_interval.is_some()),
                ] {
                    if stated {
                        return Err(SimConfigError::IntervalForADrivenDevice {
                            device: device.name.clone(),
                            setting,
                        });
                    }
                }
            }
            let packet_interval = match (
                triggered || dh.driven,
                how_often("packet_interval", &settings.packet_interval)?,
            ) {
                (true, Some(_)) => {
                    return Err(SimConfigError::IntervalForATriggeredDevice {
                        device: device.name.clone(),
                        setting: "packet_interval",
                    })
                }
                (true, None) => Duration::ZERO,
                (false, Some(interval)) => interval,
                (false, None) => {
                    return Err(SimConfigError::NoPacketInterval {
                        device: device.name.clone(),
                    })
                }
            };

            // A packet is one segment unless the file divides it, and
            // segments arrive at the packet rate unless it says otherwise.
            let segment_size = settings.segment_size.unwrap_or_else(|| {
                u32::try_from(dh.packet_size).unwrap_or(u32::MAX)
            });
            if segment_size as usize > dh.packet_size {
                return Err(SimConfigError::SegmentLargerThanPacket {
                    device: device.name.clone(),
                    segment: segment_size,
                    packet: dh.packet_size,
                });
            }

            // What this device is asked to do wrong, and whether it is
            // a device that could do it. A percentage above a hundred is
            // a misunderstanding rather than a severe fault, and a fault
            // a kind cannot have is a setting that would govern nothing.
            let faults = Faults {
                drop_percent: a_percentage(
                    &device.name,
                    "drop_percent",
                    settings.drop_percent,
                )?,
                corrupt_percent: a_percentage(
                    &device.name,
                    "corrupt_percent",
                    settings.corrupt_percent,
                )?,
                truncate_percent: a_percentage(
                    &device.name,
                    "truncate_percent",
                    settings.truncate_percent,
                )?,
                jitter: how_late("jitter", &settings.jitter)?
                    .unwrap_or_default(),
                silent_after: settings.silent_after.unwrap_or(0),
                close_after: settings.close_after.unwrap_or(0),
                ignore_trigger_percent: a_percentage(
                    &device.name,
                    "ignore_trigger_percent",
                    settings.ignore_trigger_percent,
                )?,
            };

            // A device that is not asked for anything has no requests to
            // ignore, and the setting would sit there looking as though
            // it did something.
            if faults.ignore_trigger_percent > 0 && !triggered {
                return Err(SimConfigError::FaultForTheWrongDevice {
                    device: device.name.clone(),
                    fault: "ignore_trigger_percent",
                    why: "this device sends on its own, so it is never asked \
                              for anything to ignore",
                });
            }

            // And closing a link needs a link that can be closed. A
            // datagram socket has none, and a device file, a bus or a
            // pseudo-terminal is opened by the handler rather than
            // connected to.
            if faults.close_after > 0 && !has_a_connection(&dh.endpoint) {
                return Err(SimConfigError::FaultForTheWrongDevice {
                    device: device.name.clone(),
                    fault: "close_after",
                    why: "this device has no connection to close: only a \
                          stream has one, where the handler connects and the \
                          device may hang up",
                });
            }

            // What this device is to the physical model. Refused here and
            // not ignored: a sensor joined to a terminal nothing declares
            // would send noise while looking as though it reported a
            // temperature, which is the hardest kind of simulator fault
            // to notice.
            let attached = match &model {
                None => self.attachment(&device.name, &settings, None)?,
                Some(Ok(model)) => {
                    self.attachment(&device.name, &settings, Some(model))?
                }
                Some(Err(_)) => None,
            };
            let attached = lined(&device.name, attached, &dh.endpoint)?;
            let attached = axed(&device.name, attached, &dh.endpoint)?;
            let depends = match &model {
                Some(Err(_)) => Depends::default(),
                Some(Ok(model)) => {
                    depends_of(&device.name, &settings, Some(model))?
                }
                None => depends_of(&device.name, &settings, None)?,
            };
            let chip = chipped(&device.name, attached.as_ref(), &settings, dh)?;
            let polling_interval = how_polled(
                &device.name,
                dh,
                chip.is_some(),
                packet_interval,
                settings
                    .polling_interval
                    .as_deref()
                    .map(|said| length_of_time("polling_interval", said.trim()))
                    .transpose()?,
            )?;

            // Its own end, as own_address says it, read once here.
            let by_path = matches!(
                &dh.endpoint,
                EndpointConfig::Network(network) if matches!(
                    network.protocol,
                    NetworkProtocol::UnixStream | NetworkProtocol::UnixDgram
                )
            );
            let own = settings
                .own_address
                .as_deref()
                .map(|said| own_end(&device.name, said, by_path))
                .transpose()?;

            Ok(ResolvedSim {
                depends,
                attached,
                chip,
                enabled: settings.enable.unwrap_or(false),
                // Where its node says it sends from, if it says: the file
                // may not say both, which `what_it_is` has refused.
                own_address: match &dh.sends_from {
                    Some(crate::SendsFrom::Socket(at)) => {
                        Some(at.ip().to_string())
                    }
                    Some(crate::SendsFrom::Path(path)) => Some(path.clone()),
                    None => own.as_ref().map(|(host, _)| host.clone()),
                },
                own_port: match &dh.sends_from {
                    Some(crate::SendsFrom::Socket(at)) => Some(at.port()),
                    _ => own.as_ref().and_then(|(_, port)| *port),
                },
                packet_interval,
                segment_interval: how_often(
                    "segment_interval",
                    &settings.segment_interval,
                )?
                .unwrap_or(packet_interval),
                polling_interval,
                segment_size,
                triggered,
                faults,
            })
        };

        let mut resolved: Vec<ResolvedSim> = Vec::new();
        for dh in handlers {
            match settle(dh) {
                Ok(settings) => resolved.push(settings),
                Err(e) => problems.push(e),
            }
        }

        self.unused_groups(&mut problems);

        (resolved, problems)
    }

    /// Everything wrong with this file that can be said from the names of
    /// the devices it is joined to.
    ///
    /// A configuration's devices are nodes of a graph, and what a node is
    /// settled into aboard is not a [`DHConfig`], so the rules that need one
    /// -- the kind, the transport, the intervals a triggered device may not
    /// have -- have nothing to be asked of. What is left is every rule about
    /// names, which are the whole of how the two files are joined: an entry
    /// for a device the configuration does not have, a group nobody declared
    /// or nobody uses, two entries of one name, a setting that is not one.
    ///
    /// A device with no entry is not one of them. A graph's simulator file
    /// says which of its devices are simulated -- the one a bench has for
    /// real is left out on purpose.
    ///
    /// # Arguments
    ///
    /// * `devices` - The names of the configuration's devices.
    ///
    /// # Returns
    ///
    /// Every problem found, in the order the file meets them.
    pub fn problems_by_name(&self, devices: &[&str]) -> Vec<SimConfigError> {
        let mut problems: Vec<SimConfigError> = Vec::new();
        let (groups, entries) = self.entries(devices, &mut problems);
        for device in entries.values() {
            if let Some(group) = &device.group {
                if !groups.contains_key(group.as_str()) {
                    problems.push(SimConfigError::UnknownGroup {
                        device: device.name.clone(),
                        group: group.clone(),
                    });
                }
            }
        }
        self.unused_groups(&mut problems);
        problems
    }

    /// The groups and the simulated devices by name, and what is wrong with
    /// the entries themselves: a setting that is not one, a name
    /// used twice, and a device `names` does not hold.
    ///
    /// # Arguments
    ///
    /// * `names`    - The names of the configuration's devices.
    /// * `problems` - Where the problems with the entries are added.
    ///
    /// # Returns
    ///
    /// The groups' settings and the simulated devices, each by name.
    fn entries(
        &self,
        names: &[&str],
        problems: &mut Vec<SimConfigError>,
    ) -> (BTreeMap<&str, &SimSettings>, BTreeMap<&str, &SimDevice>) {
        let mut groups: BTreeMap<&str, &SimSettings> = BTreeMap::new();
        for group in &self.simulated_device_groups {
            if let Err(e) = nothing_unknown(
                "simulated device group",
                &group.name,
                &group.unknown,
            ) {
                problems.push(e);
            }
            // Kept even when something is wrong with it, so that the devices
            // naming it are not also reported as naming a group that is not
            // there. One mistake, one problem.
            if groups
                .insert(group.name.as_str(), &group.settings)
                .is_some()
            {
                problems.push(SimConfigError::Duplicate {
                    what: "simulated device group",
                    name: group.name.clone(),
                });
            }
        }

        let mut devices: BTreeMap<&str, &SimDevice> = BTreeMap::new();
        for device in &self.simulated_devices {
            if let Err(e) = nothing_unknown(
                "simulated device",
                &device.name,
                &device.unknown,
            ) {
                problems.push(e);
            }
            if devices.insert(device.name.as_str(), device).is_some() {
                problems.push(SimConfigError::Duplicate {
                    what: "simulated device",
                    name: device.name.clone(),
                });
            }
        }

        // Whether each is simulated, from the one place it says. Asked of
        // every entry, the real ones too: an entry that says neither is as
        // wrong as one that says both, whatever it would have said.
        for device in devices.values() {
            match self.simulate_of(device) {
                // Said where the device's settings are settled.
                Err(SimConfigError::UnknownGroup { .. }) | Ok(_) => {}
                Err(e) => problems.push(e),
            }
        }

        // A name here that no data handler has would otherwise be a line with
        // no effect, which is what a misspelled handler name looks like. Not
        // asked of a device that is not simulated: it has no data handler
        // here, the handlers being the devices tcs-sim simulates, and whether
        // its name is a device's is asked where the configuration is -- see
        // `crate::graph::simulated::handlers`.
        for (name, device) in &devices {
            if self.simulate_of(device).is_ok_and(|simulated| !simulated) {
                continue;
            }
            if !names.contains(name) {
                problems.push(SimConfigError::UnknownDevice {
                    device: (*name).to_string(),
                });
            }
        }

        (groups, devices)
    }

    /// A group no device names has no effect on the simulation, which is
    /// exactly what a group whose name a device misspelled looks like.
    /// Asked after the devices, so that a reader following the problems in
    /// order meets the misspelling at the device's end first, where the name
    /// actually is.
    ///
    /// # Arguments
    ///
    /// * `problems` - Where a [`SimConfigError::UnusedGroup`] is added for
    ///                each.
    fn unused_groups(&self, problems: &mut Vec<SimConfigError>) {
        let named: BTreeSet<&str> = self
            .simulated_devices
            .iter()
            .filter_map(|device| device.group.as_deref())
            .collect();
        for unused in self
            .simulated_device_groups
            .iter()
            .filter(|group| !named.contains(group.name.as_str()))
        {
            problems.push(SimConfigError::UnusedGroup {
                group: unused.name.clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DHMode, DHName, DeviceFileConfig, EndpointConfig, NetworkConfig,
        NetworkProtocol,
    };

    /// A periodic UDP handler at `localhost:5000`.
    ///
    /// # Arguments
    ///
    /// * `name`        - The handler's name.
    /// * `packet_size` - Its packet size, in bytes.
    ///
    /// # Returns
    ///
    /// The handler.
    fn handler(name: &str, packet_size: usize) -> DHConfig {
        DHConfig {
            part: None,
            role: None,
            name: DHName::new(name),
            endpoint: EndpointConfig::Network(NetworkConfig {
                protocol: NetworkProtocol::Udp,
                address: "localhost".to_string(),
                port: 5000,
            }),
            packet_size,
            oc: None,
            ground: None,
            mode: Default::default(),
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        }
    }

    /// A device's simulated device is under the maker and part its node is
    /// under in the configuration, and one under another is refused, naming
    /// both; and the layers are read as the configuration's are, in either
    /// language.
    #[test]
    fn a_device_is_under_the_part_its_node_is_under() {
        let dir = tempfile::tempdir().expect("a directory");
        let configuration = dir.path().join("v.ytcs");
        tcsos::fs::write(
            &configuration,
            "devices:\n  - type serial:\n      - manufacturer unknown:\n          \
             - part unk-1:\n              - device: line\n                \
             path: /tmp/tcs-test-line\n                byte_length: \"8\"\n                \
             datarate: \"9600\"\n                max_length: \"64\"\n                \
             read_timeout: \"none\"\n                stop_bits: \"1\"\n",
        )
        .expect("written");
        let graph = crate::graph::Graph::load(&configuration).expect("reads");
        let sim = |part: &str| {
            parse(&format!(
                "simulated_devices:\n  - type serial:\n      - manufacturer \
                 unknown:\n          - part {part}:\n              - device: \
                 line\n                simulate: true\n                \
                 packet_interval: 1 s\n"
            ))
        };
        let agrees = sim("unk-1");
        let handlers = crate::graph::simulated::handlers_in(&graph, &agrees)
            .expect("handlers");
        assert_eq!(handlers[0].part, graph.parts.get("line").cloned());
        assert!(
            !agrees
                .problems(&handlers)
                .iter()
                .any(|p| matches!(p, SimConfigError::PartMismatch { .. })),
            "{:?}",
            agrees.problems(&handlers)
        );
        let other = sim("unk-2");
        let said = other.problems(&handlers);
        let mismatch = said
            .iter()
            .find(|p| matches!(p, SimConfigError::PartMismatch { .. }))
            .expect("another part");
        assert!(mismatch.to_string().contains("unk-2"), "{mismatch}");
        assert!(mismatch.to_string().contains("unk-1"), "{mismatch}");

        // The layers' own refusals, in both languages.
        for (text, says) in [
            (
                "simulated_devices:\n  - type serial:\n      - device: line\n",
                "under the maker and part",
            ),
            (
                "simulated_devices:\n  - type serial:\n      \
                 - manufacturer ti:\n",
                "has no parts",
            ),
            (
                "simulated_devices:\n  - type spi:\n      \
                 - manufacturer te:\n          - part tmp101:\n              \
                 - device: a\n",
                "manufacturer ti",
            ),
        ] {
            let e = read_as(crate::ConfigFormat::Yaml, text)
                .expect_err(text)
                .to_string();
            assert!(e.contains(says), "{text}: {e}");
        }
        let xml = "<simulator><simulated_devices><type name=\"serial\">\
                   <manufacturer name=\"unknown\"><part name=\"unk-1\">\
                   <device name=\"line\"><simulate>true</simulate>\
                   </device></part></manufacturer></type>\
                   </simulated_devices></simulator>";
        let read = read_as(crate::ConfigFormat::Xml, xml).expect("XML reads");
        assert_eq!(
            read.simulated_devices[0].settings.part,
            graph.parts.get("line").cloned()
        );
        let e = read_as(
            crate::ConfigFormat::Xml,
            "<simulator><simulated_devices><type name=\"serial\">\
             <device name=\"line\"/></type></simulated_devices></simulator>",
        )
        .expect_err("not under a part")
        .to_string();
        assert!(e.contains("inside the maker and part"), "{e}");
    }

    /// Reads a simulator file's text in a language with the reader alone,
    /// and not the refusals of older shapes that come before it.
    ///
    /// # Arguments
    ///
    /// * `format` - The language.
    /// * `text`   - The text.
    ///
    /// # Returns
    ///
    /// What [`crate::sim_handler::parse`] gives.
    fn read_as(
        format: crate::ConfigFormat,
        text: &str,
    ) -> TcsResult<SimConfigFile> {
        crate::sim_handler::parse(format, text)
    }

    /// Parse YAML the way a loaded file is parsed, so these tests exercise
    /// the same deserialization a real file goes through.
    fn parse(text: &str) -> SimConfigFile {
        SimConfigFile::parse(text, crate::ConfigFormat::Yaml).expect("parses")
    }

    /// Every setting the list names is a setting the file reader knows.
    ///
    /// Two statements of what a simulated device may say -- the struct the
    /// simulator reads and the list the editor builds a window from -- and two
    /// statements of one fact drift. What that would look like is a field
    /// somebody fills in that the simulator reports as a name belonging to
    /// nothing, or a setting nobody can type because the window has no field
    /// for it.
    #[test]
    fn every_setting_in_the_list_is_one_the_reader_knows() {
        // One of each, written as a file writes them, with values of the
        // right shape for the kinds that have one.
        let said: Vec<String> = SETTINGS
            .iter()
            .map(|name| {
                let value = match *name {
                    "protocol" => "udp",
                    "own_address" => "127.0.0.1",
                    "connects" => "zone.temperature",
                    "simulate" | "enable" => "true",
                    _ => "1",
                };
                format!("{name}: {value}")
            })
            .collect();
        let text = format!(
            "simulated_devices:\n  - type network:\n      - device: DH0\n\
             {}\n",
            said.iter()
                .map(|line| format!("        {line}"))
                .collect::<Vec<_>>()
                .join("\n")
        );

        let file = parse(&text);
        let device = &file.simulated_devices[0];
        assert!(
            device.unknown.is_empty(),
            "the reader does not know: {:?}",
            device.unknown.keys().collect::<Vec<_>>()
        );

        // A group states the same settings as a device.
        let text = format!(
            "simulated_device_groups:\n  - group: g\n{}\n",
            said.iter()
                .map(|line| format!("    {line}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert!(parse(&text).simulated_device_groups[0].unknown.is_empty());

        // And the other way about: every setting the reader knows is a
        // setting the list names. Asked of serde rather than counted by hand,
        // because serde is what decides which names a file may use -- and it
        // is the direction the check above cannot make, every line of that
        // file having come from the list.
        //
        // A setting the struct has and the list does not is a setting nobody
        // can type: the window is built from this list, so the field would
        // not be there to fill in.
        let known = SimSettings::default();
        let mut missing: Vec<String> = Vec::new();
        for name in serde_json::to_value(&known)
            .expect("the settings are serialisable")
            .as_object()
            .expect("an object")
            .keys()
        {
            if !SETTINGS.contains(&name.as_str()) {
                missing.push(name.clone());
            }
        }
        assert!(
            missing.is_empty(),
            "the reader knows settings the list does not name: {missing:?}"
        );
    }

    #[test]
    fn a_device_takes_its_groups_settings() {
        let file = parse(
            "
simulated_device_groups:
  - group: steady_1hz
    packet_interval: 1 s
    segment_interval: 250 ms
    simulate: true
simulated_devices:
  - type network:
      - device: DH0
        group: steady_1hz
        protocol: udp
",
        );

        let resolved = file.resolve(&[handler("DH0", 12)]).unwrap();
        assert_eq!(
            resolved[0],
            ResolvedSim {
                depends: Default::default(),
                attached: None,
                chip: None,
                packet_interval: Duration::from_millis(1000),
                segment_interval: Duration::from_millis(250),
                polling_interval: None,
                // Unstated, so a packet is one segment.
                segment_size: 12,
                triggered: false,
                faults: Default::default(),
                // Nothing stated, so the device answers from whatever the
                // system gives it.
                own_address: None,
                own_port: None,
                enabled: false,
            }
        );
    }

    #[test]
    fn a_device_overrides_its_group() {
        let file = parse(
            "
simulated_device_groups:
  - group: steady_1hz
    packet_interval: 1 s
    segment_interval: 1 s
    simulate: true
simulated_devices:
  - type network:
      - device: DH0
        group: steady_1hz
        packet_interval: 500 ms
        protocol: udp
        segment_size: 4
",
        );

        let resolved = file.resolve(&[handler("DH0", 12)]).unwrap();
        assert_eq!(resolved[0].packet_interval, Duration::from_millis(500));
        assert_eq!(resolved[0].segment_size, 4);
        // Not overridden, so still the group's.
        assert_eq!(resolved[0].segment_interval, Duration::from_millis(1000));
    }

    /// A device starts enabled where `enable` says true, its own or its
    /// group's, a device's own overriding the group's; left out, it starts
    /// disabled. The XML spells it with the value in an attribute, and says
    /// the same; a value that is neither true nor false is refused, told
    /// what to write.
    #[test]
    fn a_device_starts_enabled_where_enable_says_so() {
        let yaml = parse(
            "
simulated_device_groups:
  - group: g
    enable: true
    packet_interval: 1 s
    simulate: true
simulated_devices:
  - type network:
      - device: DH0
        group: g
        protocol: udp
      - device: DH1
        enable: false
        group: g
        protocol: udp
      - device: DH2
        packet_interval: 1 s
        protocol: udp
        simulate: true
",
        );
        let handlers =
            [handler("DH0", 4), handler("DH1", 4), handler("DH2", 4)];
        let enabled = |file: &SimConfigFile| -> Vec<bool> {
            file.resolve(&handlers)
                .expect("it fits")
                .iter()
                .map(|sim| sim.enabled)
                .collect()
        };
        assert_eq!(enabled(&yaml), [true, false, false]);

        let xml = read_as(
            crate::ConfigFormat::Xml,
            "<simulator>\
                 <simulated_device_groups><group name=\"g\">\
                 <enable value=\"true\"/>\
                 <simulate>true</simulate>\
                 <packet_interval>1 s</packet_interval></group>\
                 </simulated_device_groups>\
                 <simulated_devices><type name=\"network\">\
                 <device name=\"DH0\"><protocol>udp</protocol>\
                 <group>g</group></device>\
                 <device name=\"DH1\"><enable value=\"false\"/>\
                 <protocol>udp</protocol><group>g</group></device>\
                 <device name=\"DH2\"><protocol>udp</protocol>\
                 <packet_interval>1 s</packet_interval>\
                 <simulate>true</simulate></device>\
                 </type></simulated_devices></simulator>",
        )
        .expect("parses");
        assert_eq!(enabled(&xml), enabled(&yaml));

        let refused = read_as(
            crate::ConfigFormat::Yaml,
            "simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        enable: yes please\n",
        )
        .expect_err("neither true nor false")
        .to_string();
        assert!(
            refused.contains("neither true nor false")
                && refused.contains("enable: true"),
            "{refused}"
        );
    }

    #[test]
    fn a_device_needs_no_group() {
        let file = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: 500 ms
        protocol: udp
        simulate: true
",
        );

        let resolved = file.resolve(&[handler("DH0", 8)]).unwrap();
        // The segment interval follows the packet interval when unstated.
        assert_eq!(resolved[0].segment_interval, Duration::from_millis(500));
        assert_eq!(resolved[0].segment_size, 8);
    }

    #[test]
    fn settings_are_matched_to_handlers_by_name_not_by_order() {
        let file = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: continuous
        protocol: udp
        simulate: true
      - device: DH1
        packet_interval: 1 ms
        protocol: udp
        simulate: true
",
        );

        let resolved = file
            .resolve(&[handler("DH0", 1), handler("DH1", 2)])
            .unwrap();
        // Resolved in handler order, with each handler's own settings.
        assert_eq!(resolved[0].packet_interval, Duration::from_millis(0));
        assert_eq!(resolved[1].packet_interval, Duration::from_millis(1));
    }

    #[test]
    fn a_handler_nothing_simulates_is_an_error() {
        let file = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: continuous
        protocol: udp
        simulate: true
",
        );

        assert_eq!(
            file.resolve(&[handler("DH0", 1), handler("DH1", 1)]),
            Err(SimConfigError::Unsimulated {
                handler: "DH1".to_string()
            })
        );
    }

    #[test]
    fn a_name_matching_no_handler_is_an_error() {
        let file = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: continuous
        protocol: udp
        simulate: true
      - device: DH7
        packet_interval: continuous
        protocol: udp
        simulate: true
",
        );

        assert_eq!(
            file.resolve(&[handler("DH0", 1)]),
            Err(SimConfigError::UnknownDevice {
                device: "DH7".to_string()
            })
        );
    }

    #[test]
    fn an_undefined_group_is_an_error() {
        let file = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        group: nonesuch
        protocol: udp
",
        );

        assert_eq!(
            file.resolve(&[handler("DH0", 1)]),
            Err(SimConfigError::UnknownGroup {
                device: "DH0".to_string(),
                group: "nonesuch".to_string(),
            })
        );
    }

    /// Whether a device is simulated is said once: by the device or by its
    /// group. Neither is refused, and so is both, even where they agree.
    #[test]
    fn simulate_is_said_once_by_the_device_or_by_its_group() {
        let neither = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: 1 s
        protocol: udp
",
        );
        assert_eq!(
            neither.resolve(&[handler("DH0", 1)]),
            Err(SimConfigError::SimulateUnstated {
                device: "DH0".to_string()
            })
        );

        let both = parse(
            "
simulated_device_groups:
  - group: g
    packet_interval: 1 s
    simulate: true
simulated_devices:
  - type network:
      - device: DH0
        group: g
        protocol: udp
        simulate: true
",
        );
        assert_eq!(
            both.resolve(&[handler("DH0", 1)]),
            Err(SimConfigError::SimulateTwice {
                device: "DH0".to_string(),
                group: "g".to_string()
            })
        );

        let from_the_group = parse(
            "
simulated_device_groups:
  - group: g
    simulate: false
simulated_devices:
  - type network:
      - device: DH0
        group: g
",
        );
        assert_eq!(
            from_the_group.simulate_of(&from_the_group.simulated_devices[0]),
            Ok(false)
        );
        assert!(!from_the_group.simulates("DH0"));
    }

    /// A device that is only driven sends nothing, so it needs no interval,
    /// and one given it governs nothing and is refused.
    #[test]
    fn a_driven_device_takes_no_interval() {
        let mut heater = handler("heater", 1);
        heater.driven = true;
        let quiet = parse(
            "
simulated_devices:
  - type network:
      - device: heater
        protocol: udp
        simulate: true
",
        );
        assert!(quiet.resolve(std::slice::from_ref(&heater)).is_ok());

        let timed = parse(
            "
simulated_devices:
  - type network:
      - device: heater
        packet_interval: 1 s
        protocol: udp
        simulate: true
",
        );
        assert_eq!(
            timed.resolve(&[heater]),
            Err(SimConfigError::IntervalForADrivenDevice {
                device: "heater".to_string(),
                setting: "packet_interval",
            })
        );
    }

    /// Lines the vehicle drives on a chip are polled, every 20 ms unless the
    /// file says otherwise; and a device nothing of which is polled is
    /// refused a polling interval, saying why.
    #[test]
    fn only_driven_lines_on_a_chip_are_polled() {
        let mut lamp = handler("lamp", 1);
        lamp.endpoint = EndpointConfig::Gpio(crate::GpioConfig {
            kind: crate::node::device::gpio::Kind::Out,
            path: "/dev/gpiochip9".to_string(),
            inputs: Vec::new(),
            outputs: vec![3],
            bias: crate::Bias::None,
            debounce: None,
            state_interval: None,
            sim_address: None,
        });
        lamp.driven = true;
        lamp.part = Some(crate::graph::PartOf {
            manufacturer: "ti".to_string(),
            part: "tps22918".to_string(),
        });
        // Under its part, as a chip's lines are written; a network device is
        // under none.
        let settled = |dh: &DHConfig, kind: &str, said: &str| {
            let (part, deep) = match &dh.part {
                Some(_) => (
                    "      - manufacturer ti:\n          - part tps22918:\n",
                    "        ",
                ),
                None => ("", ""),
            };
            let said = said.replace("        ", &format!("{deep}        "));
            parse(&format!(
                "simulated_devices:\n  - type {kind}:\n{part}{deep}      \
                 - device: lamp\n{deep}        simulate: true\n{said}"
            ))
            .resolve(std::slice::from_ref(dh))
            .map(|all| all[0].polling_interval)
        };
        let stated = "        polling_interval: 5 ms\n";
        assert_eq!(
            settled(&lamp, "gpio_out", ""),
            Ok(Some(Duration::from_millis(20)))
        );
        assert_eq!(
            settled(&lamp, "gpio_out", stated),
            Ok(Some(Duration::from_millis(5)))
        );
        assert!(matches!(
            settled(&lamp, "gpio_out", "        polling_interval: often\n"),
            Err(SimConfigError::NotAnInterval { .. })
        ));

        // Reached at a sim_address, where the vehicle says each change.
        lamp.sim_address = Some("127.0.0.1:7950".parse().unwrap());
        assert_eq!(settled(&lamp, "gpio_out", ""), Ok(None));
        let refused = settled(&lamp, "gpio_out", stated).unwrap_err();
        assert!(refused.to_string().contains("sim_address"), "{refused}");

        // And a device that is neither.
        let mut heater = handler("lamp", 1);
        heater.driven = true;
        let said = "        protocol: udp\n";
        assert_eq!(settled(&heater, "network", said), Ok(None));
        assert!(matches!(
            settled(&heater, "network", &format!("{said}{stated}")),
            Err(SimConfigError::NothingPolled { .. })
        ));
    }

    /// A device on the stub that sends nothing has its registers read every
    /// 10 ms unless the file says otherwise, and one that sends has them read
    /// every packet interval unless it does; one simulated as its part, or
    /// reached at a sim_address, is refused a polling interval.
    #[test]
    fn registers_on_the_stub_are_polled() {
        let ms = Duration::from_millis;
        let bus = crate::I2cConfig {
            bus: "/dev/i2c-1".to_string(),
            address: 0x48,
            ten_bit: false,
            pec: false,
            setup: Vec::new(),
            reads: Vec::new(),
        };
        let mut switch = handler("switch", 1);
        switch.endpoint = EndpointConfig::I2c(bus.clone());
        let polled = |dh: &DHConfig, is_chip, packet_interval, stated| {
            how_polled("switch", dh, is_chip, packet_interval, stated)
        };
        let none = Duration::ZERO;
        assert_eq!(polled(&switch, false, none, None), Ok(Some(ms(10))));
        assert_eq!(
            polled(&switch, false, none, Some(ms(50))),
            Ok(Some(ms(50)))
        );
        assert_eq!(polled(&switch, false, ms(1000), None), Ok(None));
        assert_eq!(
            polled(&switch, false, ms(1000), Some(ms(50))),
            Ok(Some(ms(50)))
        );

        assert_eq!(polled(&switch, true, ms(1000), None), Ok(None));
        let refused =
            polled(&switch, true, ms(1000), Some(ms(50))).unwrap_err();
        assert!(refused.to_string().contains("packet_interval"), "{refused}");

        switch.endpoint = EndpointConfig::I2cTmass(bus);
        switch.sim_address = Some("127.0.0.1:7950".parse().unwrap());
        assert_eq!(polled(&switch, false, ms(1000), None), Ok(None));
        let refused =
            polled(&switch, false, ms(1000), Some(ms(50))).unwrap_err();
        assert!(refused.to_string().contains("sim_address"), "{refused}");
    }

    /// A segment is a piece of a packet, so one larger than the packet is
    /// refused as the file is read, and one as large is the ordinary case.
    #[test]
    fn a_segment_larger_than_its_packet_is_refused() {
        let sensor = handler("sensor", 12);
        let with = |segment: usize| {
            parse(&format!(
                "
simulated_devices:
  - type network:
      - device: sensor
        packet_interval: 1 s
        segment_size: {segment}
        protocol: udp
        simulate: true
"
            ))
        };
        let packet = sensor.packet_size;
        assert!(with(packet).resolve(std::slice::from_ref(&sensor)).is_ok());
        let error = with(packet + 1)
            .resolve(std::slice::from_ref(&sensor))
            .expect_err("a segment larger than its packet");
        assert_eq!(
            error,
            SimConfigError::SegmentLargerThanPacket {
                device: "sensor".to_string(),
                segment: u32::try_from(packet + 1).unwrap(),
                packet,
            }
        );
        assert!(error.to_string().contains("segment_size"), "{error}");
    }

    /// A device that is not simulated has no data handler here, the handlers
    /// being the devices tcs-sim simulates, and is not reported as naming
    /// none.
    #[test]
    fn a_device_that_is_not_simulated_needs_no_handler() {
        let file = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: 1 s
        protocol: udp
        simulate: true
      - device: heater
        simulate: false
",
        );
        assert!(file.simulates("DH0"));
        assert!(!file.simulates("heater"));
        assert!(file.resolve(&[handler("DH0", 1)]).is_ok());
    }

    /// A device-file handler, for the tests that need a kind that is not
    /// network.
    ///
    /// # Arguments
    ///
    /// * `name` - The handler's name.
    ///
    /// # Returns
    ///
    /// A periodic handler of `/dev/urandom`, with four-byte packets.
    fn device(name: &str) -> DHConfig {
        let mut dh = handler(name, 4);
        dh.endpoint = EndpointConfig::DeviceFile(DeviceFileConfig {
            path: "/dev/urandom".to_string(),
        });
        dh
    }

    /// A setting written empty is a setting not stated.
    ///
    /// Which is what lets the editor write a new simulator configuration as a
    /// form -- every setting of every device, empty until somebody fills one
    /// in -- and have the file load all the same. Before this an empty
    /// numeric setting was a type error, so a form was a file written to be
    /// rejected.
    #[test]
    fn a_setting_written_empty_is_a_setting_not_stated() {
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             drop_percent: \"\"\n        \
             packet_interval: \"\"\n        \
             protocol: \"\"\n        \
             silent_after: \"\"\n        \
             simulate: true\n",
        );
        let said = &file.simulated_devices[0].settings;
        assert_eq!(said.dh_type.as_deref(), Some("network"), "its type's");
        assert_eq!(said.protocol, None);
        assert_eq!(said.packet_interval, None);
        assert_eq!(said.drop_percent, None);
        assert_eq!(said.silent_after, None);

        // And a value that is there and wrong is still refused, which is the
        // half of this that must not have moved. A length of time is kept as
        // written and read where it is resolved -- as a graph's attributes are
        // -- so the refusal is there and names the value and the setting.
        let said = format!(
            "{}",
            parse(
                "simulated_devices:\n  \
                 - type network:\n      \
                 - device: DH0\n        \
                 packet_interval: often\n        \
                 protocol: udp\n        \
                 simulate: true\n"
            )
            .resolve(&[handler("DH0", 12)])
            .expect_err("\"often\" is not a length of time")
        );
        assert!(said.contains("often"), "{said}");
        assert!(said.contains("packet_interval"), "{said}");
    }

    /// The device configuration's `address` and `port`, written here, are
    /// answered with the file they belong in.
    ///
    /// They are the two attributes someone writing a simulator file beside a
    /// tcspecial configuration is likeliest to copy across, and the simulator
    /// takes where a device is from that file -- so such a line is not so much
    /// a mistake as a statement in the wrong file, and is answered as one. The
    /// answer also names what this file may say instead, the two being easy to
    /// confuse.
    #[test]
    fn where_the_device_is_belongs_in_the_other_file() {
        for plain in [
            "address: localhost",
            "port: 5000",
            // What the device configuration spells it now, which is the one
            // likeliest of all to be copied across.
            "device_interface: localhost:5000",
        ] {
            let file = parse(&format!(
                "simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        simulate: true\n        \
                 protocol: udp\n        \
                 packet_interval: 100 ms\n        {plain}\n"
            ));
            let said =
                format!("{}", file.resolve(&[handler("DH0", 4)]).unwrap_err());
            assert!(
                said.contains("tcspecial configuration file")
                    && said.contains("DH0"),
                "writing {plain} should name the file it belongs in: {said}"
            );
            assert!(
                said.contains("own_address"),
                "and what this file may say instead: {said}"
            );
        }

        // A group is read the same way.
        let file = parse(
            "simulated_device_groups:\n  \
             - group: g\n    \
             packet_interval: 100 ms\n    \
             port: 5000\n    \
             simulate: true\n\
             simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             group: g\n        \
             protocol: udp\n",
        );
        let said =
            format!("{}", file.resolve(&[handler("DH0", 4)]).unwrap_err());
        assert!(
            said.contains("tcspecial configuration file")
                && said.contains("\"g\""),
            "the error should name the group: {said}"
        );
    }

    /// A datagram device may be given the socket it answers from.
    ///
    /// The other end of the link from the one the tcspecial configuration
    /// states: a datagram device reaches out to a handler that is waiting, so
    /// its own address is otherwise whatever the system gives it, and nothing
    /// else says what it should be.
    #[test]
    fn a_datagram_device_may_be_told_what_to_bind() {
        let settled = |extra: &str, dh: &DHConfig| {
            parse(&format!(
                "simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        simulate: true\n        \
                 protocol: udp\n        \
                 packet_interval: 100 ms\n{extra}"
            ))
            .resolve(std::slice::from_ref(dh))
        };
        let udp = handler("DH0", 4);

        // Nothing stated, which is what every simulator file asked for before
        // this existed: any interface, and a port the system chooses.
        let plain = settled("", &udp).expect("resolves");
        assert_eq!(
            (plain[0].own_address.as_deref(), plain[0].own_port),
            (None, None)
        );

        let told = settled("        own_address: 127.0.0.1:7000\n", &udp)
            .expect("resolves");
        assert_eq!(told[0].own_address.as_deref(), Some("127.0.0.1"));
        assert_eq!(told[0].own_port, Some(7000));

        // A port on any interface is the common case, and a host alone
        // leaves the port to the system.
        let any = settled("        own_address: 0.0.0.0:7000\n", &udp)
            .expect("resolves");
        assert_eq!(any[0].own_address.as_deref(), Some("0.0.0.0"));
        assert_eq!(any[0].own_port, Some(7000));
        let host = settled("        own_address: 127.0.0.1\n", &udp)
            .expect("resolves");
        assert_eq!(host[0].own_port, None);

        // A port that is not one is refused, naming the setting.
        let said = format!(
            "{}",
            settled("        own_address: 127.0.0.1:seven\n", &udp)
                .unwrap_err()
        );
        assert!(
            said.contains("own_address") && said.contains("seven"),
            "{said}"
        );

        // But not the handler's own socket: two sockets cannot be one, and a
        // device told to bind it would fail at the bind with nothing to say
        // about which file was wrong.
        let said = format!(
            "{}",
            settled("        own_address: localhost:5000\n", &udp).unwrap_err()
        );
        assert!(
            said.contains("the handler's own end") && said.contains("5000"),
            "{said}"
        );
    }

    /// A device whose node says where it sends from is simulated from there,
    /// and a simulator file that says so again is refused: the vehicle reads
    /// that address and no other, so a second statement could only be the same
    /// or a simulated device the vehicle turned away.
    #[test]
    fn a_device_that_says_where_it_sends_from_is_simulated_from_there() {
        let mut sending = handler("DH0", 4);
        sending.sends_from =
            Some(crate::SendsFrom::Socket("127.0.0.1:7001".parse().unwrap()));
        let file = |extra: &str| {
            parse(&format!(
                "simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        simulate: true\n        \
                 protocol: udp\n        \
                 packet_interval: 100 ms\n{extra}"
            ))
        };

        let resolved = file("")
            .resolve(std::slice::from_ref(&sending))
            .expect("resolves");
        assert_eq!(
            (resolved[0].own_address.as_deref(), resolved[0].own_port),
            (Some("127.0.0.1"), Some(7001))
        );

        for stated in ["own_address: 127.0.0.1", "own_address: 127.0.0.1:7001"]
        {
            let said = format!(
                "{}",
                file(&format!("        {stated}\n"))
                    .resolve(std::slice::from_ref(&sending))
                    .unwrap_err()
            );
            assert!(said.contains("sends_from"), "{stated}: {said}");
        }
    }

    /// But a triggered one may not: it is the end that waits, at the address
    /// the tcspecial configuration gives, because the trigger is the first
    /// word and tcspecial sends it there. An address of its own would be a
    /// setting nothing reads.
    #[test]
    fn a_triggered_datagram_device_has_no_address_of_its_own() {
        let mut asked = handler("DH0", 4);
        asked.mode = DHMode::Triggered {
            trigger: b"READ".to_vec(),
            interval: Duration::from_millis(500),
        };
        let file = |extra: &str| {
            parse(&format!(
                "simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        simulate: true\n        \
                 protocol: udp\n{extra}"
            ))
        };

        file("")
            .resolve(std::slice::from_ref(&asked))
            .expect("one that states nothing resolves");
        for stated in ["own_address: 127.0.0.1", "own_address: 0.0.0.0:7000"] {
            let said = format!(
                "{}",
                file(&format!("        {stated}\n"))
                    .resolve(std::slice::from_ref(&asked))
                    .unwrap_err()
            );
            let setting = stated.split(':').next().unwrap();
            assert!(
                said.contains(setting) && said.contains("triggered"),
                "{stated}: {said}"
            );
        }
    }

    /// Only a device with an address of its own to bind may be told what to
    /// bind.
    #[test]
    fn only_a_datagram_device_binds_an_address_of_its_own() {
        // A stream device is the end that waits, so it binds the address the
        // device configuration gives it; another stated here would be two
        // answers to where it is.
        let mut stream = handler("DH0", 4);
        stream.endpoint = EndpointConfig::Network(NetworkConfig {
            protocol: NetworkProtocol::Tcp,
            address: "localhost".to_string(),
            port: 5000,
        });
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             packet_interval: 100 ms\n        \
             own_address: 0.0.0.0:7000\n        \
             protocol: tcp\n        \
             simulate: true\n",
        );
        let said = format!("{}", file.resolve(&[stream]).unwrap_err());
        assert!(
            said.contains("own_address") && said.contains("the end that waits"),
            "{said}"
        );

        // A Unix datagram device answers from a path, so its address is
        // one.
        let mut socket = handler("DH0", 4);
        socket.endpoint = EndpointConfig::Network(NetworkConfig {
            protocol: NetworkProtocol::UnixDgram,
            address: "/tmp/dh.sock".to_string(),
            port: 0,
        });
        let path = |extra: &str| {
            parse(&format!(
                "simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        simulate: true\n        \
                 protocol: unix_dgram\n        \
                 packet_interval: 100 ms\n{extra}"
            ))
            .resolve(std::slice::from_ref(&socket))
        };
        let own = "        own_address: /tmp/dh-device.sock\n";
        assert!(path(own).is_ok());

        // And not the handler's own path.
        let said = format!(
            "{}",
            path("        own_address: /tmp/dh.sock\n").unwrap_err()
        );
        assert!(said.contains("/tmp/dh.sock"), "{said}");

        // A device file has no address at all.
        let file = parse(
            "simulated_devices:\n  \
             - type device-file:\n      \
             - device: DH0\n        \
             packet_interval: continuous\n        \
             own_address: 0.0.0.0:7000\n        \
             simulate: true\n",
        );
        let said = format!("{}", file.resolve(&[device("DH0")]).unwrap_err());
        assert!(
            said.contains("device") && said.contains("network"),
            "{said}"
        );
    }

    /// A simulator file names the devices of its own set, and two sets may
    /// name theirs alike.
    ///
    /// The rule that a name is defined once reaches no further than the file.
    /// Each simulator file is resolved against the tcspecial configuration
    /// beside it, so two sets using the same names are two sets, not a clash --
    /// and the shipped sets rely on it.
    #[test]
    fn two_simulator_files_may_name_their_devices_alike() {
        let a_set = |interval: &str| {
            parse(&format!(
                "simulated_device_groups:\n  - group: steady\n    simulate: \
                 true\n    \
                 packet_interval: {interval}\n\
                 simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        protocol: udp\n        \
                 group: steady\n"
            ))
        };

        // One name and one group name, in two files that know nothing of each
        // other, each resolved against its own tcspecial configuration.
        let first = a_set("1 s")
            .resolve(&[handler("DH0", 12)])
            .expect("the first set");
        let second = a_set("250 ms")
            .resolve(&[handler("DH0", 8)])
            .expect("the second set");

        assert_eq!(first[0].packet_interval, Duration::from_secs(1));
        assert_eq!(
            second[0].packet_interval,
            Duration::from_millis(250),
            "the two sets simulate different devices under the one name"
        );
    }

    /// A misspelled setting is refused, not ignored.
    ///
    /// The worst silence in either file: it says what was wanted, nothing
    /// complains, and the run does something else. A device asked to drop a
    /// tenth of its packets through a misspelling drops none, and looks
    /// exactly like one that was never asked.
    #[test]
    fn a_word_that_is_not_a_setting_is_refused() {
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             drop_percnt: 10\n        \
             packet_interval: 100 ms\n        \
             protocol: udp\n        \
             simulate: true\n",
        );
        let said =
            format!("{}", file.resolve(&[handler("DH0", 4)]).unwrap_err());
        assert!(
            said.contains("drop_percnt") && said.contains("not a setting"),
            "the error should name the word it does not know: {said}"
        );

        // A group's settings are read the same way, and a group is where a
        // misspelling hides best: it is read once and applies to every
        // device that names it.
        let file = parse(
            "simulated_device_groups:\n  \
             - group: slow\n    \
             packet_intervl_ms: 100\n    \
             simulate: true\n\
             simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             group: slow\n        \
             protocol: udp\n",
        );
        let said =
            format!("{}", file.resolve(&[handler("DH0", 4)]).unwrap_err());
        assert!(
            said.contains("packet_intervl_ms") && said.contains("slow"),
            "the error should name the group and the word: {said}"
        );
    }

    /// And the sections of the file itself, for the same reason.
    #[test]
    fn a_section_that_is_not_a_section_is_refused() {
        let text = "simulated_device:\n  - name: DH0\n    simulate: true\n    \
             packet_interval: 100 ms\n";
        let e = read_as(crate::ConfigFormat::Yaml, text).expect_err(
            "a file whose one section is misspelled describes nothing",
        );
        let said = format!("{e}");
        assert!(
            said.contains("simulated_device"),
            "the error should name the section: {said}"
        );
    }

    /// A simulator file paired with the wrong tcspecial configuration is
    /// caught.
    ///
    /// This is what the kind and the transport are stated twice for. Two
    /// device sets that differ only in how their device is reached have the
    /// same handler names -- one is commonly a copy of the other -- and the
    /// two files are joined by name alone, so nothing else in either file
    /// would notice the mismatch. The simulator would bind a datagram socket
    /// for a handler that is going to connect to a stream, and the run would
    /// look like a device that never sends.
    #[test]
    fn a_simulator_file_paired_with_the_wrong_device_file_is_caught() {
        // The simulator file of the datagram set, against the tcspecial
        // configuration of the stream set.
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             packet_interval: 1 s\n        \
             protocol: udp\n        \
             simulate: true\n",
        );

        let mut stream = handler("DH0", 4);
        stream.endpoint = EndpointConfig::Network(NetworkConfig {
            protocol: NetworkProtocol::Tcp,
            address: "localhost".to_string(),
            port: 5000,
        });

        let said = format!("{}", file.resolve(&[stream]).unwrap_err());
        assert!(
            said.contains("udp")
                && said.contains("tcp")
                && said.contains("DH0"),
            "the error should name the device and both transports: {said}"
        );

        // And the same file against the device it was written for.
        let datagram = handler("DH0", 4);
        file.resolve(&[datagram])
            .expect("the file its tcspecial configuration was written for");
    }

    /// A disagreement about the kind itself, which is the same mistake one
    /// step larger.
    #[test]
    fn the_two_files_cannot_disagree_about_the_kind() {
        let file = parse(
            "simulated_devices:\n  \
             - type device-file:\n      \
             - device: DH0\n        \
             packet_interval: 1 s\n        \
             simulate: true\n",
        );
        let said =
            format!("{}", file.resolve(&[handler("DH0", 4)]).unwrap_err());
        assert!(
            said.contains("device") && said.contains("network"),
            "the error should name the kind each file gives: {said}"
        );
    }

    /// Saying nothing is not agreement.
    ///
    /// A device that stated no kind could not be checked against anything,
    /// so a simulated device is written under its type, and one that is not
    /// is refused as the file is read, shown how one is written.
    #[test]
    fn a_simulated_device_says_what_it_stands_in_for() {
        let e = read_as(
            crate::ConfigFormat::Yaml,
            "simulated_devices:\n  - device: DH0\n    \
                 simulate: true\n    packet_interval: 1 s\n",
        )
        .expect_err("a device under no type");
        assert!(
            e.to_string().contains("`- type network:`"),
            "the error should say what to write: {e}"
        );

        // A network device says which transport, too, for the same reason:
        // the kind alone would not have caught the pairing above.
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             packet_interval: 1 s\n        \
             simulate: true\n",
        );
        let said =
            format!("{}", file.resolve(&[handler("DH0", 4)]).unwrap_err());
        assert!(
            said.contains("protocol: udp"),
            "the error should say which transport to write: {said}"
        );
    }

    /// A transport belongs to a network device and to no other kind.
    #[test]
    fn only_a_network_device_has_a_transport() {
        let file = parse(
            "simulated_devices:\n  \
             - type device-file:\n      \
             - device: DH0\n        \
             packet_interval: continuous\n        \
             protocol: udp\n        \
             simulate: true\n",
        );
        let said = format!("{}", file.resolve(&[device("DH0")]).unwrap_err());
        assert!(
            said.contains("device") && said.contains("protocol"),
            "{said}"
        );

        // And a device-file node that states none resolves, which is the
        // whole of what one has to say about how it is reached.
        let file = parse(
            "simulated_devices:\n  \
             - type device-file:\n      \
             - device: DH0\n        \
             packet_interval: continuous\n        \
             simulate: true\n",
        );
        file.resolve(&[device("DH0")])
            .expect("a device needs no transport");
    }

    /// A word that names no kind, or no transport, is refused with the words
    /// that would have worked.
    #[test]
    fn a_kind_or_a_transport_that_is_neither_is_refused() {
        let said = read_as(
            crate::ConfigFormat::Yaml,
            "simulated_devices:\n  \
                 - type netwrok:\n      \
                 - device: DH0\n        \
                 packet_interval: 1 s\n        \
                 simulate: true\n",
        )
        .expect_err("no kind of device")
        .to_string();
        assert!(
            said.contains("netwrok")
                && said.contains("network")
                && said.contains("i2c"),
            "the error should list the kinds: {said}"
        );

        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             packet_interval: 1 s\n        \
             protocol: udb\n        \
             simulate: true\n",
        );
        let said =
            format!("{}", file.resolve(&[handler("DH0", 4)]).unwrap_err());
        assert!(
            said.contains("udb") && said.contains("unix_dgram"),
            "the error should list the transports: {said}"
        );
    }

    /// How a device is reached may come from its group, like everything
    /// else a device does not state but its type.
    #[test]
    fn a_group_may_carry_what_simulating_its_devices_takes() {
        let file = parse(
            "simulated_device_groups:\n  \
             - group: datagrams\n    \
             packet_interval: 1 s\n    \
             protocol: udp\n    \
             simulate: true\n\
             simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             group: datagrams\n      \
             - device: DH1\n        \
             group: datagrams\n",
        );
        file.resolve(&[handler("DH0", 4), handler("DH1", 4)])
            .expect("a group of devices reached the same way");
    }

    /// A type is said by the entry a device is written under and nowhere
    /// else: a group says none, and a device none of its own; and an entry
    /// is named by its word, and not by `name`.
    #[test]
    fn a_type_is_the_one_a_device_is_written_under() {
        for (text, says) in [
            (
                "simulated_device_groups:\n  - group: g\n    type: network\n",
                "says no type",
            ),
            (
                "simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        type: network\n",
                "no type of its own",
            ),
            (
                "simulated_devices:\n  - type network:\n      \
                 - name: DH0\n",
                "`- device: <name>`",
            ),
            (
                "simulated_device_groups:\n  - name: g\n",
                "`- group: <name>`",
            ),
            (
                "simulated_devices:\n  - type network:\n      \
                 - device: a\n  - type network:\n      - device: b\n",
                "written twice",
            ),
            ("simulated_devices:\n  - type spi:\n", "no devices"),
            (
                "simulated_devices:\n  - type device-file:\n      - simulate: true\n",
                "no name",
            ),
        ] {
            let e = read_as(crate::ConfigFormat::Yaml, text)
                .expect_err(text)
                .to_string();
            assert!(e.contains(says), "{text}: {e}");
            assert!(e.contains("line"), "{text}: {e}");
        }
    }

    /// The XML spelling is grouped as the YAML is, a device named by the
    /// name attribute of its element, and reads the same; and either is
    /// held in name order, whatever order it is written in.
    #[test]
    fn the_xml_spelling_is_grouped_as_the_yaml_is() {
        let xml = read_as(
            crate::ConfigFormat::Xml,
            "<simulator>\
                 <simulated_device_groups><group name=\"g\">\
                 <simulate>true</simulate>\
                 <packet_interval>1 s</packet_interval></group>\
                 </simulated_device_groups>\
                 <simulated_devices><type name=\"network\">\
                 <device name=\"DH1\"><protocol>udp</protocol>\
                 <group>g</group></device>\
                 <device name=\"DH0\"><protocol>udp</protocol>\
                 <group>g</group></device>\
                 </type></simulated_devices></simulator>",
        )
        .expect("parses");
        let yaml = parse(
            "simulated_devices:\n  - type network:\n      \
             - device: DH0\n        protocol: udp\n        group: g\n      \
             - device: DH1\n        protocol: udp\n        group: g\n\
             simulated_device_groups:\n  - group: g\n    simulate: true\n    \
             packet_interval: 1 s\n",
        );
        let names = |file: &SimConfigFile| -> Vec<String> {
            file.simulated_devices
                .iter()
                .map(|p| p.name.clone())
                .collect()
        };
        assert_eq!(names(&xml), ["DH0", "DH1"]);
        assert_eq!(names(&xml), names(&yaml));
        let handlers = [handler("DH0", 4), handler("DH1", 4)];
        assert_eq!(xml.resolve(&handlers), yaml.resolve(&handlers));
        assert!(xml.resolve(&handlers).is_ok());

        let e = read_as(
            crate::ConfigFormat::Xml,
            "<simulator><simulated_devices><type name=\"network\">\
                 <device name=\"a\" type=\"network\"/>\
                 </type></simulated_devices></simulator>",
        )
        .expect_err("a type of its own")
        .to_string();
        assert!(e.contains("no type of its own"), "{e}");
    }

    /// The faults are the simulator's alone, and are checked for being
    /// possible before a run is started on them.
    #[test]
    fn a_fault_is_checked_before_a_run_is_started_on_it() {
        // A percentage is nought to a hundred. Anything else is a
        // misunderstanding rather than a severe fault.
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             drop_percent: 150\n        \
             packet_interval: 100 ms\n        \
             protocol: udp\n        \
             simulate: true\n",
        );
        let e = file.resolve(&[handler("DH0", 4)]).unwrap_err();
        let said = format!("{e}");
        assert!(
            said.contains("percentage") && said.contains("150"),
            "{said}"
        );

        // A device that sends on its own is never asked for anything, so it
        // has no request to ignore.
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             ignore_trigger_percent: 50\n        \
             packet_interval: 100 ms\n        \
             protocol: udp\n        \
             simulate: true\n",
        );
        let e = file.resolve(&[handler("DH0", 4)]).unwrap_err();
        let said = format!("{e}");
        assert!(
            said.contains("ignore_trigger_percent")
                && said.contains("sends on its own"),
            "{said}"
        );

        // And hanging up needs a link to hang up. handler() makes a UDP
        // device, which has none.
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             close_after: 10\n        \
             packet_interval: 100 ms\n        \
             protocol: udp\n        \
             simulate: true\n",
        );
        let e = file.resolve(&[handler("DH0", 4)]).unwrap_err();
        let said = format!("{e}");
        assert!(
            said.contains("close_after")
                && said.contains("no connection to close"),
            "{said}"
        );
    }

    /// An event device is simulated with or without a sim_address: with
    /// none, tcs-sim makes its dummy device through uinput.
    #[test]
    fn an_event_device_is_simulated_with_or_without_a_sim_address() {
        let stick = |sim_address: Option<std::net::SocketAddr>| DHConfig {
            part: None,
            role: None,
            name: DHName::new("stick"),
            endpoint: EndpointConfig::Evdev(crate::types::EvdevConfig {
                path: "/dev/input/event0".to_string(),
                axes: vec![crate::node::device::evdev::Axis {
                    code: 0,
                    minimum: -100,
                    maximum: 100,
                }],
            }),
            packet_size: 4,
            oc: None,
            ground: None,
            mode: DHMode::Periodic,
            stale_interval: None,
            sends_from: None,
            sim_address,
            driven: false,
        };
        assert_eq!(simulable(&stick(None)), Ok(()));
        let at = "127.0.0.1:7950".parse().expect("an address");
        assert_eq!(simulable(&stick(Some(at))), Ok(()));
    }

    /// A USB device is simulated only at its sim_address: with none it is
    /// refused, saying to give one, tcs-sim not playing its dummy device
    /// yet.
    #[test]
    fn a_usb_device_is_simulated_only_at_its_sim_address() {
        let device = |sim_address: Option<std::net::SocketAddr>| DHConfig {
            part: None,
            role: None,
            name: DHName::new("spectrometer"),
            endpoint: EndpointConfig::Usb(crate::types::UsbConfig {
                vendor: 0x1209,
                product: 0x0001,
                serial: None,
                in_endpoint: Some(0x81),
                out_endpoint: None,
                in_transfer: 64,
            }),
            packet_size: 64,
            oc: None,
            ground: None,
            mode: DHMode::Periodic,
            stale_interval: None,
            sends_from: None,
            sim_address,
            driven: false,
        };
        let why = simulable(&device(None)).expect_err("no sim_address");
        assert!(
            why.contains("1209:0001") && why.contains("sim_address"),
            "{why}"
        );
        let at = "127.0.0.1:7950".parse().expect("an address");
        assert_eq!(simulable(&device(Some(at))), Ok(()));
    }

    /// A Bluetooth sensor is simulated only at its sim_address: with none
    /// it is refused, saying to give one, there being no dummy sensor.
    #[test]
    fn a_bluetooth_sensor_is_simulated_only_at_its_sim_address() {
        let sensor = |sim_address: Option<std::net::SocketAddr>| DHConfig {
            part: None,
            role: None,
            name: DHName::new("thermometer"),
            endpoint: EndpointConfig::Bluetooth(
                crate::types::BluetoothConfig {
                    adapter: "hci0".to_string(),
                    address: [0xc4, 0x7c, 0x8d, 0x6a, 0x3e, 0x91],
                    random: false,
                    service: [0; 16],
                    characteristic: [1; 16],
                    notify: false,
                    duplicates:
                        crate::node::device::bluetooth::Duplicates::Refuse,
                    read: false,
                    write: false,
                },
            ),
            packet_size: 64,
            oc: None,
            ground: None,
            mode: DHMode::Periodic,
            stale_interval: None,
            sends_from: None,
            sim_address,
            driven: false,
        };
        let why = simulable(&sensor(None)).expect_err("no sim_address");
        assert!(
            why.contains("C4:7C:8D:6A:3E:91") && why.contains("sim_address"),
            "{why}"
        );
        let at = "127.0.0.1:7960".parse().expect("an address");
        assert_eq!(simulable(&sensor(Some(at))), Ok(()));
    }

    /// A camera is simulated only at its sim_address: with none it is
    /// refused, saying to give one, tcs-sim having no way to make one.
    #[test]
    fn a_camera_is_simulated_only_at_its_sim_address() {
        let camera = |sim_address: Option<std::net::SocketAddr>| DHConfig {
            part: None,
            role: None,
            name: DHName::new("camera"),
            endpoint: EndpointConfig::V4l2(crate::types::V4l2Config {
                path: "/dev/video0".to_string(),
                width: 160,
                height: 120,
                pixel_format: "GREY".to_string(),
                buffers: 2,
            }),
            packet_size: 16,
            oc: None,
            ground: None,
            mode: DHMode::Periodic,
            stale_interval: None,
            sends_from: None,
            sim_address,
            driven: false,
        };
        let why = simulable(&camera(None)).expect_err("no sim_address");
        assert!(
            why.contains("camera") && why.contains("sim_address"),
            "{why}"
        );
        let at = "127.0.0.1:7960".parse().expect("an address");
        assert_eq!(simulable(&camera(Some(at))), Ok(()));
    }

    /// A PTP clock is simulated only at its sim_address: with none it is
    /// refused, saying to give one, tcs-sim having no way to make one.
    #[test]
    fn a_clock_is_simulated_only_at_its_sim_address() {
        let clock = |sim_address: Option<std::net::SocketAddr>| DHConfig {
            part: None,
            role: None,
            name: DHName::new("clock"),
            endpoint: EndpointConfig::Phc(crate::types::PhcConfig {
                path: "/dev/ptp0".to_string(),
            }),
            packet_size: 16,
            oc: None,
            ground: None,
            mode: DHMode::Periodic,
            stale_interval: None,
            sends_from: None,
            sim_address,
            driven: false,
        };
        let why = simulable(&clock(None)).expect_err("no sim_address");
        assert!(
            why.contains("PTP clock") && why.contains("sim_address"),
            "{why}"
        );
        let at = "127.0.0.1:7950".parse().expect("an address");
        assert_eq!(simulable(&clock(Some(at))), Ok(()));
    }

    /// The faults a file states reach the device, and a group carries them
    /// for the devices that share them.
    #[test]
    fn the_faults_reach_the_device_through_its_group() {
        let stream = |name: &str| DHConfig {
            part: None,
            role: None,
            name: DHName::new(name),
            endpoint: EndpointConfig::Network(NetworkConfig {
                protocol: NetworkProtocol::Tcp,
                address: "localhost".to_string(),
                port: 5000,
            }),
            packet_size: 4,
            oc: None,
            ground: None,
            mode: DHMode::Periodic,
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };

        let file = parse(
            "simulated_device_groups:\n  \
             - group: flaky\n    \
             drop_percent: 10\n    \
             jitter: 25 ms\n    \
             packet_interval: 100 ms\n    \
             simulate: true\n\
             simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             close_after: 7\n        \
             group: flaky\n        \
             protocol: tcp\n",
        );

        let resolved = file.resolve(&[stream("DH0")]).expect("resolves");
        assert_eq!(
            resolved[0].faults,
            Faults {
                drop_percent: 10,
                jitter: Duration::from_millis(25),
                close_after: 7,
                ..Faults::default()
            },
            "a device takes its group's faults and states its own beside them"
        );
        assert!(resolved[0].faults.any());
    }

    /// A file that says nothing about faults asks for a device that works,
    /// which is what every simulator configuration written before these
    /// existed asked for.
    #[test]
    fn a_file_with_no_faults_asks_for_a_device_that_works() {
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             packet_interval: 100 ms\n        \
             protocol: udp\n        \
             simulate: true\n",
        );
        let resolved = file.resolve(&[handler("DH0", 4)]).expect("resolves");
        assert_eq!(resolved[0].faults, Faults::default());
        assert!(!resolved[0].faults.any());
    }

    /// Neither interval belongs to a triggered device here.
    ///
    /// It sends when it is asked, so a packet interval would govern nothing,
    /// and the segments of one answer go as fast as they can. The rate such a
    /// device is asked at is the device configuration's packet interval,
    /// which is the whole of the division: one name, in whichever file the
    /// device's kind puts it.
    #[test]
    fn a_triggered_device_has_no_timing_here_at_all() {
        let triggered = |name: &str| DHConfig {
            part: None,
            role: None,
            name: DHName::new(name),
            endpoint: EndpointConfig::Network(NetworkConfig {
                protocol: NetworkProtocol::Tcp,
                address: "localhost".to_string(),
                port: 5000,
            }),
            packet_size: 4,
            oc: None,
            ground: None,
            mode: DHMode::Triggered {
                trigger: b"READ\r".to_vec(),
                interval: Duration::from_millis(500),
            },
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };

        for stated in ["packet_interval: 1 s", "segment_interval: 1 s"] {
            let named = stated.split(':').next().unwrap();

            // Stated by the device itself.
            let file = parse(&format!(
                "simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        simulate: true\n        \
                 protocol: tcp\n        {stated}\n"
            ));
            let said =
                format!("{}", file.resolve(&[triggered("DH0")]).unwrap_err());
            assert!(
                said.contains(named)
                    && said.contains("polling_interval in the device"),
                "{stated}: {said}"
            );

            // And taken from the group it names, which reaches the device
            // exactly as its own would: a device that inherited a rate it
            // may not state would be governed by a group it
            // only joined for the settings it may.
            let file = parse(&format!(
                "simulated_device_groups:\n  - group: driven\n    simulate: \
                 true\n    {stated}\n\
                 simulated_devices:\n  - type network:\n      \
                 - device: DH0\n        protocol: tcp\n        \
                 group: driven\n"
            ));
            let said =
                format!("{}", file.resolve(&[triggered("DH0")]).unwrap_err());
            assert!(
                said.contains(named)
                    && said.contains("polling_interval in the device"),
                "{stated}, inherited: {said}"
            );
        }

        // What such a device may still say is how it divides an answer:
        // that is its own business, however it was prompted.
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             protocol: tcp\n        \
             segment_size: 2\n        \
             simulate: true\n",
        );
        let resolved = file
            .resolve(&[triggered("DH0")])
            .expect("a segment size is not a rate");
        assert_eq!(resolved[0].segment_size, 2);
        assert_eq!(
            resolved[0].packet_interval,
            Duration::ZERO,
            "it sends when it is asked"
        );
        assert_eq!(
            resolved[0].segment_interval,
            Duration::ZERO,
            "and its segments as fast as they can"
        );
    }

    /// A triggered device takes no interval here, and a periodic one must
    /// have one. Which kind it is, this file does not decide.
    ///
    /// The division is the point: how fast tcspecial polls a device is
    /// flight behaviour and is written in the device configuration, while
    /// how fast a simulated device produces data of its own is a choice
    /// about the simulation and is written here. A file that stated an
    /// interval for a triggered device would be making a choice it does not
    /// have, and the setting would govern nothing.
    #[test]
    fn a_triggered_device_takes_no_interval_here() {
        let triggered = |name: &str| DHConfig {
            part: None,
            role: None,
            name: DHName::new(name),
            // A stream, which is a kind the simulator can simulate a triggered
            // device on: see `simulable`.
            endpoint: EndpointConfig::Network(NetworkConfig {
                protocol: NetworkProtocol::Tcp,
                address: "localhost".to_string(),
                port: 5000,
            }),
            packet_size: 4,
            oc: None,
            ground: None,
            mode: DHMode::Triggered {
                trigger: b"READ".to_vec(),
                interval: Duration::from_millis(500),
            },
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };

        // Stated, and refused in terms of where it belongs.
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             packet_interval: 1 s\n        \
             protocol: tcp\n        \
             simulate: true\n",
        );
        let e = file.resolve(&[triggered("DH0")]).unwrap_err();
        let said = format!("{e}");
        assert!(
            said.contains("device configuration") && said.contains("triggered"),
            "{said}"
        );

        // Not stated, which is what a triggered device's settings look like:
        // the segment settings still apply, since how a device divides an
        // answer is its own business.
        let file = parse(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             protocol: tcp\n        \
             segment_size: 2\n        \
             simulate: true\n",
        );
        let resolved = file
            .resolve(&[triggered("DH0")])
            .expect("a triggered device needs no interval");
        assert!(resolved[0].triggered);
        assert_eq!(
            resolved[0].packet_interval,
            Duration::ZERO,
            "it sends when it is asked"
        );
        assert_eq!(resolved[0].segment_size, 2);
    }

    /// A device the simulator has nothing to be is refused by the file's own
    /// rules, so that `tcs-verify` says what tcs-sim will.
    #[test]
    fn a_device_nothing_can_simulate_is_refused() {
        let device = DHConfig {
            part: None,
            role: None,
            name: DHName::new("DH0"),
            endpoint: EndpointConfig::DeviceFile(DeviceFileConfig {
                path: "/dev/urandom".to_string(),
            }),
            packet_size: 4,
            oc: None,
            ground: None,
            mode: DHMode::Triggered {
                trigger: b"READ".to_vec(),
                interval: Duration::from_millis(500),
            },
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };
        let file = parse(
            "simulated_devices:\n  \
             - type device-file:\n      \
             - device: DH0\n        \
             simulate: true\n",
        );
        let problems = file.problems(&[device]);
        assert!(
            matches!(
                problems.as_slice(),
                [SimConfigError::CannotSimulate { device, .. }]
                    if device == "DH0"
            ),
            "{problems:?}"
        );
        assert!(
            format!("{}", problems[0]).contains("triggered"),
            "{}",
            problems[0]
        );
    }

    #[test]
    fn a_device_with_no_interval_anywhere_is_an_error() {
        let file = parse(
            "
simulated_device_groups:
  - group: sizes_only
    segment_size: 4
    simulate: true
simulated_devices:
  - type network:
      - device: DH0
        group: sizes_only
        protocol: udp
",
        );

        assert_eq!(
            file.resolve(&[handler("DH0", 8)]),
            Err(SimConfigError::NoPacketInterval {
                device: "DH0".to_string()
            })
        );
    }

    /// As fast as the device can be driven is a word, and a nought is told
    /// that word.
    ///
    /// The one value a length of time cannot be is nought -- every other
    /// reader of one refuses it -- so the exception this file needs is a word
    /// rather than a value that means something here and nowhere else. A file
    /// that arrives at `0 s` by accident asks for the fastest thing the
    /// simulator does, which is why it is refused and told what to write.
    #[test]
    fn as_fast_as_it_can_be_driven_is_a_word() {
        let file = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: continuous
        protocol: udp
        simulate: true
",
        );
        let resolved = file
            .resolve(&[handler("DH0", 8)])
            .expect("the word is read");
        assert_eq!(resolved[0].packet_interval, Duration::from_millis(0));
        // And the segments of one packet, which is the other setting it means
        // anything in.
        let file = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: 1 s
        protocol: udp
        segment_interval: continuous
        simulate: true
",
        );
        let resolved = file
            .resolve(&[handler("DH0", 8)])
            .expect("the word is read");
        assert_eq!(
            (resolved[0].packet_interval, resolved[0].segment_interval),
            (Duration::from_secs(1), Duration::ZERO)
        );

        // A nought says nothing this file reads, and is told the word.
        for nought in ["0 s", "0 ms", "0.0 s"] {
            let file = parse(&format!(
                "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: {nought}
        protocol: udp
        simulate: true
"
            ));
            let why = file
                .resolve(&[handler("DH0", 8)])
                .expect_err(&format!("{nought} should be refused"))
                .to_string();
            assert!(why.contains("packet_interval"), "{why}");
            assert!(why.contains(CONTINUOUS), "{nought}: {why}");
        }

        // And the word is only for how often something is produced: a packet
        // cannot be late continuously, and no jitter is the setting left out.
        let file = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        jitter: continuous
        packet_interval: 1 s
        protocol: udp
        simulate: true
",
        );
        let why = file
            .resolve(&[handler("DH0", 8)])
            .expect_err("jitter is a length of time")
            .to_string();
        assert!(why.contains("jitter") && why.contains("no jitter"), "{why}");
    }

    #[test]
    fn a_group_no_device_names_is_an_error() {
        let file = parse(
            "
simulated_device_groups:
  - group: continuous
    packet_interval: continuous
    simulate: true
  - group: steady_1hz
    packet_interval: 1 s
    simulate: true
simulated_devices:
  - type network:
      - device: DH0
        group: steady_1hz
        protocol: udp
",
        );

        assert_eq!(
            file.resolve(&[handler("DH0", 12)]),
            Err(SimConfigError::UnusedGroup {
                group: "continuous".to_string()
            })
        );
    }

    #[test]
    fn a_misspelled_group_is_reported_from_the_device_not_the_group() {
        // The typo leaves the group unnamed and the name undefined at once;
        // the device's end is where the misspelling actually is.
        let file = parse(
            "
simulated_device_groups:
  - group: steady_1hz
    packet_interval: 1 s
    simulate: true
simulated_devices:
  - type network:
      - device: DH0
        group: steady_1hx
        protocol: udp
",
        );

        assert_eq!(
            file.resolve(&[handler("DH0", 12)]),
            Err(SimConfigError::UnknownGroup {
                device: "DH0".to_string(),
                group: "steady_1hx".to_string(),
            })
        );
    }

    #[test]
    fn a_repeated_name_is_an_error() {
        let groups = parse(
            "
simulated_device_groups:
  - group: g
    packet_interval: 1 ms
    simulate: true
  - group: g
    packet_interval: 2 ms
    simulate: true
simulated_devices:
  - type network:
      - device: DH0
        group: g
        protocol: udp
",
        );
        assert_eq!(
            groups.resolve(&[handler("DH0", 1)]),
            Err(SimConfigError::Duplicate {
                what: "simulated device group",
                name: "g".to_string()
            })
        );

        let devices = parse(
            "
simulated_devices:
  - type network:
      - device: DH0
        packet_interval: 1 ms
        protocol: udp
        simulate: true
      - device: DH0
        packet_interval: 2 ms
        protocol: udp
        simulate: true
",
        );
        assert_eq!(
            devices.resolve(&[handler("DH0", 1)]),
            Err(SimConfigError::Duplicate {
                what: "simulated device",
                name: "DH0".to_string()
            })
        );
    }

    #[test]
    fn a_device_handlers_packet_size_still_sizes_its_segments() {
        let file = parse(
            "
simulated_devices:
  - type device-file:
      - device: DEV
        packet_interval: continuous
        simulate: true
",
        );

        let mut dh = handler("DEV", 1);
        dh.endpoint = EndpointConfig::DeviceFile(DeviceFileConfig {
            path: "/dev/urandom".to_string(),
        });

        let resolved = file.resolve(&[dh]).unwrap();
        assert_eq!(resolved[0].segment_size, 1);
    }

    /// A device on a raw socket is refused by the simulator, saying why,
    /// rather than run as one that looks simulated and is not.
    #[test]
    fn a_raw_device_is_not_simulated() {
        let dh = DHConfig {
            role: None,
            endpoint: EndpointConfig::Network(crate::NetworkConfig {
                protocol: NetworkProtocol::Raw(
                    crate::IpProtocol::of(253).expect("a number"),
                ),
                address: "10.0.0.7".to_string(),
                port: 0,
            }),
            ..handler("sounder", 64)
        };
        let said = simulable(&dh).expect_err("nothing can simulate it");
        assert!(
            said.contains("raw socket") && said.contains("CAP_NET_RAW"),
            "{said}"
        );
    }

    /// An event device's axes are each joined to a ratio output: by a
    /// mapping of each axis's name to its terminal, or by one terminal for
    /// a device of one axis, both making [`Attached::Axes`] in the node's
    /// order. Each way of getting that wrong is refused, saying what to
    /// write.
    #[test]
    fn an_event_devices_axes_are_each_joined_to_a_ratio() {
        use crate::node::device::evdev::Axis;
        let stick = |codes: &[u16]| DHConfig {
            role: None,
            endpoint: EndpointConfig::Evdev(crate::types::EvdevConfig {
                path: "/tmp/stick".to_string(),
                axes: codes
                    .iter()
                    .map(|&code| Axis {
                        code,
                        minimum: -100,
                        maximum: 100,
                    })
                    .collect(),
            }),
            part: Some(crate::graph::PartOf {
                manufacturer: "unknown".to_string(),
                part: "unk-1".to_string(),
            }),
            ..handler("stick", 8)
        };
        let file = |lines: &str| {
            parse(&format!(
                "world:\n  ambient_temp: \"283.15 K\"\n  physical:\n    \
                 components:\n      - type joystick_3_4:\n          - \
                 component: joystick_3_4\n          - component: other\n\
                 \x20     - type battery:\n\
                 \x20         - component: battery\n            capacity: \
                 \"0.2 Ah\"\n            charge: \"0.6\"\n            empty: \
                 \"24 V\"\n            full: \"33.2 V\"\n            \
                 resistance: \"0.05 ohm\"\n      - type load:\n          - \
                 component: camera\n            current: \"2 A\"\n    \
                 connections:\n      - from: camera.current\n        to: \
                 battery.offered\n      - from: joystick_3_4.x\n        \
                 to: other.set_x\n\
                 simulated_devices:\n  - type evdev:\n      - manufacturer \
                 unknown:\n          - part unk-1:\n              - device: \
                 stick\n                simulate: true\n                \
                 packet_interval: 100 ms\n                {lines}\n"
            ))
        };
        let at = |terminal: &str| At {
            component: "joystick_3_4".to_string(),
            terminal: terminal.to_string(),
        };

        let both = "connects: { ABS_Y: joystick_3_4.y, ABS_X: joystick_3_4.x }";
        let resolved = file(both).resolve(&[stick(&[0, 1])]).expect("mapped");
        assert_eq!(
            resolved[0].attached,
            Some(Attached::Axes {
                at: vec![at("x"), at("y")]
            })
        );
        let resolved = file("connects: joystick_3_4.x")
            .resolve(&[stick(&[0])])
            .expect("one axis, one terminal");
        assert_eq!(
            resolved[0].attached,
            Some(Attached::Axes { at: vec![at("x")] })
        );

        for (codes, lines, words) in [
            (
                &[0u16, 1][..],
                "connects: joystick_3_4.x",
                "the node reads 2 axes: join each to its own, connects: \
                 { ABS_X: ..., ABS_Y: ... }",
            ),
            (
                &[0, 1],
                "connects: { ABS_X: joystick_3_4.x }",
                "the node reads ABS_Y, and connects joins it to nothing",
            ),
            (
                &[0],
                "connects: { ABS_Z: joystick_3_4.x }",
                "connects joins ABS_Z, and the node reads ABS_X",
            ),
            (
                &[0, 1],
                "connects: { ABS_X: joystick_3_4.x, ABS_Y: other.y }",
                "connects joins axes to joystick_3_4 and to other",
            ),
            (&[0], "connects: battery.voltage", "which is in V"),
            (
                &[0],
                "connects: joystick_3_4.x\n                noise: \"0.01 ratio\"",
                "take out offset, noise",
            ),
        ] {
            let why = file(lines)
                .resolve(&[stick(codes)])
                .expect_err(words)
                .to_string();
            assert!(why.contains(words), "{words:?} not in {why}");
        }
    }

    /// A register-mapped INA226 is simulated as its part: its connects
    /// joins each thing it measures to a terminal in that measurement's
    /// unit, and it gives its shunt. Each way of getting that wrong is
    /// refused, saying what to write; a device under a part tcs-sim has no
    /// model of is refused, told which it can simulate; and a device that
    /// is not a chip gives no shunt.
    #[test]
    fn a_register_mapped_device_is_simulated_as_its_part() {
        use crate::graph::PartOf;
        let monitor = |part: &str| DHConfig {
            role: None,
            part: Some(PartOf {
                manufacturer: "ti".to_string(),
                part: part.to_string(),
            }),
            endpoint: EndpointConfig::I2c(crate::I2cConfig {
                bus: "/dev/i2c-1".to_string(),
                address: 0x40,
                ten_bit: false,
                pec: false,
                setup: Vec::new(),
                reads: vec![crate::RegisterRead {
                    register: 2,
                    bytes: 2,
                }],
            }),
            ..handler("eps", 2)
        };
        let file = |part: &str, lines: &str| {
            parse(&format!(
                "world:\n  ambient_temp: \"283.15 K\"\n  physical:\n    \
                 components:\n      - type battery:\n          - component: \
                 battery\n            capacity: \"0.2 Ah\"\n            charge: \
                 \"0.6\"\n            empty: \"24 V\"\n            full: \
                 \"33.2 V\"\n            resistance: \"0.05 ohm\"\n      \
                 - type load:\n          - component: camera\n            \
                 current: \"2 A\"\n    connections:\n      - from: \
                 camera.current\n        to: battery.offered\n\
                 simulated_devices:\n  - type i2c:\n      - manufacturer ti:\n\
                 \x20         - part {part}:\n              - device: eps\n\
                 \x20               simulate: true\n\
                 \x20               packet_interval: 100 ms\n{lines}"
            ))
        };
        let line = |text: &str| format!("                {text}\n");
        let connects = line(
            "connects: { bus_voltage: battery.voltage, current: camera.current }",
        );
        let shunt = line("shunt: \"2 mohm\"");

        let resolved = file("ina226", &(connects.clone() + &shunt))
            .resolve(&[monitor("ina226")])
            .expect("it is simulated");
        assert_eq!(
            resolved[0].chip,
            Some(ChipSim {
                part: PartOf {
                    manufacturer: "ti".to_string(),
                    part: "ina226".to_string(),
                },
                shunt: Some(0.002),
            })
        );
        assert!(matches!(
            &resolved[0].attached,
            Some(Attached::Measures { at }) if at.len() == 2
        ));

        for (lines, words) in [
            (connects.clone(), "gives none: give its resistance"),
            (
                line("connects: battery.voltage") + &shunt,
                "measures bus_voltage and current: join each",
            ),
            (
                line("connects: { bus_voltage: battery.voltage }") + &shunt,
                "measures current, and connects joins it to nothing",
            ),
            (
                line(
                    "connects: { bus_voltage: battery.voltage, current: \
                     battery.voltage }",
                ) + &shunt,
                "which is in V",
            ),
            (
                line(
                    "connects: { bus_voltage: battery.voltage, power: \
                     camera.current }",
                ) + &shunt,
                "joins power, and the ina226 measures",
            ),
            (connects.clone() + &line("shunt: \"2 mV\""), "is in mV"),
        ] {
            let why = file("ina226", &lines)
                .resolve(&[monitor("ina226")])
                .expect_err(words)
                .to_string();
            assert!(why.contains(words), "{words:?} not in {why}");
        }

        let why = file("unk-1", &(connects.clone() + &shunt))
            .resolve(&[DHConfig {
                role: None,
                part: Some(PartOf {
                    manufacturer: "ti".to_string(),
                    part: "unk-1".to_string(),
                }),
                ..monitor("unk-1")
            }])
            .expect_err("no model")
            .to_string();
        assert!(why.contains("it can simulate ti ina226"), "{why}");

        let why = parse(
            "simulated_devices:\n  - type network:\n      - device: DH0\n\
             \x20       simulate: true\n        protocol: udp\n\
             \x20       packet_interval: 1 s\n\
             \x20       shunt: \"2 mohm\"\n",
        )
        .resolve(&[handler("DH0", 12)])
        .expect_err("not a chip")
        .to_string();
        assert!(why.contains("shunt is a current monitor's"), "{why}");
    }

    /// The physical model the attachment tests join to: two heaters warming
    /// one zone, as the thermostat example's does.
    const MODEL: &str = "ambient_temp: \"283.15 K\"
physical:
  components:
    - type heater:
        - component: heater_1
          power: \"60 W\"
          voltage: \"28 V\"
        - component: heater_2
          power: \"60 W\"
          voltage: \"28 V\"
    - type thermal_mass:
        - component: zone
          capacity: \"20 J/K\"
          time_constant: 50 s
  connections:
    - from: heater_1.heat
      to: zone.heat
    - from: heater_2.heat
      to: zone.heat
";

    /// A simulator file joined to [`MODEL`], with a sensor DH0, a heater
    /// DH1 and a heater DH2, each with what `sensor`, `heater` and `other`
    /// say of it.
    ///
    /// # Arguments
    ///
    /// * `sensor` - The sensor's settings, one per line.
    /// * `heater` - The first heater's.
    /// * `other`  - The second heater's.
    ///
    /// # Returns
    ///
    /// The file, parsed, with the model as its physical section.
    fn joined(sensor: &str, heater: &str, other: &str) -> SimConfigFile {
        let indent = |lines: &str| {
            lines
                .lines()
                .map(|line| format!("        {line}\n"))
                .collect::<String>()
        };
        let entry = |name: &str, lines: &str| {
            format!(
                "      - device: {name}\n        simulate: true\n        \
                 protocol: udp\n        packet_interval: 100 ms\n{}",
                indent(lines)
            )
        };
        let mut file = parse(&format!(
            "simulated_devices:\n  - type network:\n{}{}{}",
            entry("DH0", sensor),
            entry("DH1", heater),
            entry("DH2", other)
        ));
        file.world =
            Some(WorldSection::parse(MODEL).expect("the model parses"));
        file
    }

    /// The three handlers [`joined`] simulates.
    ///
    /// # Returns
    ///
    /// DH0, of two bytes, and DH1 and DH2, of one.
    fn handlers() -> [DHConfig; 3] {
        [handler("DH0", 2), handler("DH1", 1), handler("DH2", 1)]
    }

    /// What a well-joined file's simulated devices are.
    const SENSOR: &str = "connects: zone.temperature";
    const HEATER_1: &str = "connects: heater_1.on";
    const HEATER_2: &str = "connects: heater_2.on";

    /// A device joined straight to one of a zone's own heaters is refused
    /// while the zone states no power for that heater, told what to write,
    /// and is taken once it does.
    #[test]
    fn a_zones_own_heater_joined_needs_its_power() {
        let mut file = joined(SENSOR, "connects: zone.heater_1", HEATER_2);
        let err = file.physical().unwrap_err().to_string();
        assert!(
            err.contains("heater_1 is joined")
                && err.contains("heater_1_power: \"4 W\""),
            "{err}"
        );

        let powered = MODEL.replace(
            "time_constant: 50 s",
            "time_constant: 50 s\n          heater_1_power: \"4 W\"",
        );
        file.world =
            Some(WorldSection::parse(&powered).expect("the model parses"));
        let said = match file.physical() {
            Ok(_) => String::new(),
            Err(err) => err.to_string(),
        };
        assert!(!said.contains("heater_1_power"), "{said}");
    }

    /// A device that reads a sun's overhead is refused where the sun is in
    /// orbit, which has no level face: a rule about an output, which fails
    /// where only inputs are asked about.
    #[test]
    fn overhead_is_read_only_on_a_surface() {
        let mut file = joined("connects: sun.overhead", HEATER_1, HEATER_2);
        let with_sun = MODEL.replace(
            "    - type thermal_mass:",
            "    - type sun:\n        - component: sun\n          \
             period: 90 min\n          eclipse: \"0.3\"\n    \
             - type thermal_mass:",
        );
        file.world =
            Some(WorldSection::parse(&with_sun).expect("the model parses"));
        let err = file.physical().unwrap_err().to_string();
        assert!(err.contains("states no latitude"), "{err}");
    }

    /// A device reads a control's world-side output, and is refused at a
    /// moc-side one, told which side it reads.
    #[test]
    fn a_device_reads_the_world_side() {
        let with_controls = MODEL
            .replace(
                "    - type thermal_mass:",
                "    - type constant:\n        - component: c\n          \
                 value_type: u16\n          value: 5\n    \
                 - type toggle_switch:\n        - component: t\n          \
                 value_type: u16\n          off_value: 0\n    \
                 - type thermal_mass:",
            )
            .replace(
                "  connections:\n",
                "  connections:\n    - from: c.moc-out\n      to: t.moc-in\n",
            );
        let attached = |sensor: &str| {
            let mut file = joined(sensor, HEATER_1, HEATER_2);
            file.world = Some(
                WorldSection::parse(&with_controls).expect("the model parses"),
            );
            file.resolve(&handlers())
                .map(|_| ())
                .map_err(|err| err.to_string())
        };
        let why = attached("connects: c.moc-out").expect_err("the moc side");
        assert!(
            why.contains("c.moc-out") && why.contains("the moc side"),
            "{why}"
        );
        attached("connects: c.world-out").expect("the constant is read");
        attached("connects: t.world-out").expect("the switch is read");
    }

    /// A simulator file that still declares its masses itself is refused,
    /// told where they go now; one naming a model in a file of its own is
    /// refused, told to move it in; and one with its model in its world
    /// section reads it.
    #[test]
    fn the_model_is_the_worlds() {
        let dir = tempfile::tempdir().expect("a directory");
        let sim = dir.path().join("set-sim.yaml");
        tcsos::fs::write(
            &sim,
            "thermal_mass:\n  - name: basic\n    environment: \"1\"\n    \
             time_constant: 1 s\n",
        )
        .expect("written");
        let why = SimConfigFile::load(&sim).expect_err("moved").to_string();
        assert!(why.contains("world section"), "{why}");

        tcsos::fs::write(&sim, "physics: set-physics.yaml\n").expect("written");
        let why = SimConfigFile::load(&sim).expect_err("named").to_string();
        assert!(why.contains("set-physics.yaml"), "{why}");
        assert!(why.contains("components:"), "{why}");

        let inline: String =
            MODEL.lines().map(|line| format!("  {line}\n")).collect();
        tcsos::fs::write(&sim, format!("world:\n{inline}")).expect("written");
        let file = SimConfigFile::load(&sim).expect("it reads its model");
        let world = file.world.expect("a model");
        assert_eq!(world.physical.components.len(), 3);
        assert_eq!(world.ambient_temp.as_deref(), Some("283.15 K"));
    }

    /// What the editor offers a device watching lines is what a file may
    /// join it to: a decision output and nothing else; any other device
    /// may be joined to any terminal.
    #[test]
    fn a_device_watching_lines_joins_only_decisions() {
        let heater =
            crate::node::physical::terminals_of("heater").expect("a type");
        let joins = |watches: bool| -> Vec<&str> {
            heater
                .iter()
                .filter(|t| may_join(watches, t))
                .map(|t| t.name)
                .collect()
        };
        assert_eq!(joins(true), ["heating"]);
        assert_eq!(
            joins(false),
            ["on", "heat", "current", "heating", "supply"]
        );
    }

    /// Which subdiagram's page each component is drawn on is read from the
    /// `tcs-cfge` section, by page; none is no page.
    #[test]
    fn the_physical_pages_are_read_from_the_tcs_cfge_section() {
        let file = parse(
            "tcs-cfge:\n  nodes:\n    - { node: zone, x: -160, y: 34 }\n  \
             pages:\n    thermostat-common: [zone, heater_1]\n",
        );
        let pages = file.tcs_cfge.expect("a tcs-cfge section").pages;
        assert_eq!(pages["thermostat-common"], ["zone", "heater_1"]);
        let file = parse("tcs-cfge:\n  nodes: []\n");
        assert!(file.tcs_cfge.expect("a tcs-cfge section").pages.is_empty());
    }

    /// Where the editor drew each physical component is read from the
    /// `tcs-cfge` section, a position for a component the world has not is
    /// kept, and a position that is not two whole numbers is refused, named.
    #[test]
    fn the_physical_positions_are_read_from_the_tcs_cfge_section() {
        let file = parse(
            "tcs-cfge:\n  nodes:\n    - { node: zone, x: -160, y: 34 }\n    \
             - { node: gone, x: -160, y: 98 }\n",
        );
        let placed = file.tcs_cfge.expect("a tcs-cfge section").nodes;
        assert_eq!(placed.len(), 2);
        assert_eq!(
            (placed[0].name.as_str(), placed[0].x, placed[0].y),
            ("zone", -160, 34)
        );
        assert!(parse("description: none\n").tcs_cfge.is_none());

        let why = SimConfigFile::parse(
            "tcs-cfge:\n  nodes:\n    - { node: zone, x: left, y: 34 }\n",
            ConfigFormat::Yaml,
        )
        .expect_err("not a number")
        .to_string();
        assert!(why.contains("zone") && why.contains("left"), "{why}");
        let why = SimConfigFile::parse(
            "tcs-cfge:\n  places: []\n",
            ConfigFormat::Yaml,
        )
        .expect_err("not a key the section has")
        .to_string();
        assert!(why.contains("places"), "{why}");
    }

    /// The gateway section reads a bit error rate and a seed, blank is
    /// unstated, and a rate that is no probability is refused as the file
    /// is read.
    #[test]
    fn the_gateway_section_reads_a_bit_error_rate_from_nought_to_one() {
        let file = parse("gateway:\n  bit_error_rate: 1e-6\n  seed: 42\n");
        assert_eq!(
            file.gateway,
            Some(SimGateway {
                bit_error_rate: Some(1e-6),
                seed: Some(GatewaySeed::Given(42)),
            })
        );
        let random =
            parse("gateway:\n  bit_error_rate: 1e-6\n  seed: random\n");
        assert_eq!(
            random.gateway.and_then(|g| g.seed),
            Some(GatewaySeed::Random)
        );
        let why = SimConfigFile::parse(
            "gateway:\n  bit_error_rate: 1e-6\n  seed: lucky\n",
            ConfigFormat::Yaml,
        )
        .expect_err("neither a number nor random")
        .to_string();
        assert!(why.contains("lucky") && why.contains("random"), "{why}");
        let blank = parse("gateway:\n  bit_error_rate:\n  seed:\n");
        assert_eq!(blank.gateway, Some(SimGateway::default()));
        assert!(parse("description: none\n").gateway.is_none());
        for bad in ["1.5", "-1e-6", "lots"] {
            let why = SimConfigFile::parse(
                &format!("gateway:\n  bit_error_rate: {bad}\n"),
                ConfigFormat::Yaml,
            )
            .expect_err("not a probability")
            .to_string();
            assert!(
                why.contains("not a probability") || why.contains(bad),
                "{why}"
            );
        }
        let why = SimConfigFile::parse(
            "gateway:\n  error_rate: 1e-6\n",
            ConfigFormat::Yaml,
        )
        .expect_err("not a key the section has")
        .to_string();
        assert!(why.contains("error_rate"), "{why}");
    }

    /// A sensor joined to an output reports it, in its unit, and a heater
    /// joined to an input drives it.
    #[test]
    fn a_simulated_device_reports_an_output_or_drives_an_input() {
        let file = joined(SENSOR, HEATER_1, HEATER_2);
        let resolved = file.resolve(&handlers()).unwrap();
        assert_eq!(
            resolved[0].attached,
            Some(Attached::Reports {
                at: At::parse("t", "zone.temperature").unwrap(),
                unit: crate::unit::Unit::Kelvin,
                offset: 0.0,
                sensor: SensorErrors::default(),
            })
        );
        assert_eq!(
            resolved[1].attached,
            Some(Attached::Drives {
                at: At::parse("t", "heater_1.on").unwrap(),
                kind: Kind::Decision,
            })
        );
        assert!(file.physical().unwrap().is_some());
    }

    /// A GPIO device watching lines is pulled to a decision for each line,
    /// one terminal a line; a count that is not the lines', or a list of
    /// terminals on anything else, is refused, and one terminal on one line
    /// is a pull too.
    #[test]
    fn gpio_lines_are_pulled_one_terminal_a_line() {
        let at = |said: &str| At::parse("connects", said).expect("a terminal");
        let gpio = |lines: Vec<u32>| {
            EndpointConfig::Gpio(crate::GpioConfig {
                kind: crate::node::device::gpio::Kind::In,
                path: "/dev/gpiochip1".to_string(),
                inputs: lines,
                outputs: Vec::new(),
                bias: crate::Bias::None,
                debounce: None,
                state_interval: Some(Duration::from_secs(1)),
                sim_address: None,
            })
        };
        let two = Attached::Pulls {
            at: vec![at("heater_1.heating"), at("heater_2.heating")],
        };
        assert!(matches!(
            lined("p", Some(two.clone()), &gpio(vec![2, 3])),
            Ok(Some(Attached::Pulls { at })) if at.len() == 2
        ));
        let why = lined("p", Some(two.clone()), &gpio(vec![2]))
            .expect_err("two terminals and one line");
        assert!(why.to_string().contains("2 terminals"), "{why}");
        let why = lined(
            "p",
            Some(two),
            &EndpointConfig::Network(crate::NetworkConfig {
                protocol: crate::NetworkProtocol::Udp,
                address: "127.0.0.1".to_string(),
                port: 5204,
            }),
        )
        .expect_err("a list off a GPIO device");
        assert!(why.to_string().contains("only a GPIO device"), "{why}");
        let one = Attached::Signals {
            at: at("heater_1.heating"),
        };
        assert!(matches!(
            lined("p", Some(one), &gpio(vec![2])),
            Ok(Some(Attached::Pulls { at })) if at.len() == 1
        ));
    }

    /// A connection that names nothing, or a terminal no simulated device can
    /// be joined to, is refused, saying which.
    #[test]
    fn a_wrong_connects_is_refused() {
        for (sensor, said) in [
            ("connects: zone", "joined by a dot"),
            ("connects: zone.colour", "no terminal \"colour\""),
            ("connects: room.temperature", "no component \"room\""),
            ("connects: zone.heat", "which a connection joins too"),
            ("noise: \"0.1 K\"", "connects to none"),
        ] {
            let err = joined(sensor, HEATER_1, HEATER_2)
                .resolve(&handlers())
                .unwrap_err()
                .to_string();
            assert!(err.contains(said), "{said:?} not in: {err}");
        }

        // And one with no model to be in.
        let mut file = joined(SENSOR, HEATER_1, HEATER_2);
        file.world = None;
        let err = file.resolve(&handlers()).unwrap_err().to_string();
        assert!(err.contains("has no physical model"), "{err}");
    }

    /// A simulated device drives an engine's throttle, a value, and another
    /// reports a body's contact, a decision, which takes no sensor's errors.
    #[test]
    fn a_simulated_device_drives_a_value_and_signals_a_decision() {
        let mut file = joined(
            "connects: lander.contact",
            "connects: engine.throttle",
            "connects: lander.altitude",
        );
        file.world = Some(
            WorldSection::parse(
                "physical:
  components:
    - type body:
        - component: lander
          altitude: \"500 m\"
          gravity: \"1.62 m/s2\"
          mass: \"1500 kg\"
          velocity: \"-20 m/s\"
    - type engine:
        - component: engine
          fuel: \"800 kg\"
          isp: 311 s
          thrust: \"16000 N\"
  connections:
    - { from: engine.force, to: lander.force }
    - { from: engine.flow, to: lander.flow }
",
            )
            .expect("the model parses"),
        );
        let resolved = file.resolve(&handlers()).expect("it resolves");
        assert_eq!(
            resolved[0].attached,
            Some(Attached::Signals {
                at: At::parse("t", "lander.contact").unwrap(),
            })
        );
        assert_eq!(
            resolved[1].attached,
            Some(Attached::Drives {
                at: At::parse("t", "engine.throttle").unwrap(),
                kind: Kind::Value(crate::unit::Unit::Ratio),
            })
        );

        file.simulated_devices[0].settings.noise = Some("0.1 m".to_string());
        let err = file.resolve(&handlers()).unwrap_err().to_string();
        assert!(err.contains("is a decision"), "{err}");
    }

    /// What the old settings said is refused, told what says it now.
    #[test]
    fn the_old_settings_are_told_what_they_are_now() {
        for old in ["reads: basic", "heats: basic", "rate: \"3.0\""] {
            let err = joined(&format!("{SENSOR}\n{old}"), HEATER_1, HEATER_2)
                .resolve(&handlers())
                .unwrap_err()
                .to_string();
            assert!(err.contains("connects: zone.temperature"), "{err}");
        }
    }

    /// An input driven twice, or driven and connected too, or a heater's
    /// on joined to nothing, or a component nothing is joined to, is
    /// refused at its component.
    #[test]
    fn inputs_are_driven_once_and_components_are_joined() {
        let err = joined(SENSOR, HEATER_1, HEATER_1).physical().unwrap_err();
        assert!(err.to_string().contains("both drive heater_1.on"), "{err}");
        assert_eq!(err.about(), About::PhysicalComponent("heater_1".into()));

        let err = joined(SENSOR, HEATER_1, "").physical().unwrap_err();
        assert!(err.to_string().contains("heater_2.on is joined"), "{err}");

        let mut file = joined(SENSOR, HEATER_1, HEATER_2);
        let model = file.world.as_mut().expect("a model");
        model.physical.components.push(
            crate::node::physical::Component::ThermalMass(
                crate::node::physical::thermal_mass::ThermalMass {
                    name: "spare".to_string(),
                    moved_environment: None,
                    time_constant: Some("50 s".to_string()),
                    capacity: "20 J/K".to_string(),
                    swing: None,
                    period: None,
                    wander: None,
                    wander_time: None,
                    start: None,
                    heater_1_power: None,
                    heater_2_power: None,
                },
            ),
        );
        let err = file.physical().unwrap_err().to_string();
        assert!(err.contains("\"spare\": nothing is joined"), "{err}");
    }

    /// The tcs-sim section may name the thermostat tcs-sim simulates.
    #[test]
    fn the_tcs_sim_section_names_a_thermostat() {
        let file = parse(
            "tcs-sim:
  ready: \"127.0.0.1:7999\"
  thermostat: thermostat
",
        );
        assert_eq!(
            file.tcs_sim.map(|t| t.thermostats),
            Some(vec!["thermostat".to_string()])
        );
    }

    /// It may name several, separated by commas; and none is none.
    #[test]
    fn the_tcs_sim_section_names_several_thermostats() {
        let file = parse(
            "tcs-sim:
  ready: \"127.0.0.1:7999\"
  thermostat: \"fore, aft\"
",
        );
        assert_eq!(
            file.tcs_sim.map(|t| t.thermostats),
            Some(vec!["fore".to_string(), "aft".to_string()])
        );
        let file = parse("tcs-sim:\n  ready: \"127.0.0.1:7999\"\n");
        assert_eq!(file.tcs_sim.map(|t| t.thermostats), Some(Vec::new()));
    }

    /// A blank name between commas, or one named twice, is refused.
    #[test]
    fn a_blank_or_repeated_thermostat_is_refused() {
        for (names, why) in
            [("fore,,aft", "blank name"), ("fore,fore", "named twice")]
        {
            let text = format!(
                "tcs-sim:\n  ready: \"127.0.0.1:7999\"\n  thermostat: \
                 \"{names}\"\n"
            );
            let err = read_as(crate::ConfigFormat::Yaml, &text)
                .expect_err("refused")
                .to_string();
            assert!(err.contains(why), "{err}");
        }
    }

    /// A sensor's errors and offset resolve in its terminal's unit.
    #[test]
    fn errors_resolve_in_the_terminals_unit() {
        let file = joined(
            "connects: zone.temperature\noffset: \"-0.3 K\"\n\
             noise: \"0.05 K\"\naccuracy: \"0.5 K\"\ndrift: \"0.1 K\"\n\
             drift_time: 10 min\nlag: 3 s",
            HEATER_1,
            HEATER_2,
        );
        let resolved = file.resolve(&handlers()).unwrap();
        assert_eq!(
            resolved[0].attached,
            Some(Attached::Reports {
                at: At::parse("t", "zone.temperature").unwrap(),
                unit: crate::unit::Unit::Kelvin,
                offset: -0.3,
                sensor: SensorErrors {
                    noise: 0.05,
                    accuracy: 0.5,
                    drift: Wander {
                        size: 0.1,
                        time: Duration::from_secs(600),
                    },
                    lag: Duration::from_secs(3),
                },
            })
        );
    }

    /// A sensor's error on a heater, an error in another unit, a size
    /// without its time constant or the other way round, and a negative
    /// size are refused.
    #[test]
    fn misplaced_errors_are_refused() {
        for (sensor, heater, said) in [
            (
                SENSOR,
                "connects: heater_1.on\nnoise: \"1 K\"",
                "this one drives heater_1.on",
            ),
            (
                "connects: zone.temperature\nnoise: \"0.1 V\"",
                HEATER_1,
                "is in V, and noise is in K",
            ),
            (
                "connects: zone.temperature\nnoise: \"0.1\"",
                HEATER_1,
                "has no unit",
            ),
            (
                "connects: zone.temperature\ndrift: \"0.1 K\"",
                HEATER_1,
                "drift_time is not set",
            ),
            (
                "connects: zone.temperature\ndrift_time: 1 s",
                HEATER_1,
                "drift is not set",
            ),
            (
                "connects: zone.temperature\nnoise: \"-1 K\"",
                HEATER_1,
                "less than nought",
            ),
            (
                "connects: zone.temperature\nlag: 0 s",
                HEATER_1,
                "no interval at all",
            ),
        ] {
            let err = joined(sensor, heater, HEATER_2)
                .resolve(&handlers())
                .unwrap_err()
                .to_string();
            assert!(err.contains(said), "{said:?} not in: {err}");
        }
    }

    /// What a device needs of the model to work resolves into a supply and
    /// a range; and one of a pair without the other, a supply that is not a
    /// voltage, an `at` that is not a thermal mass or has no range, a range
    /// the wrong way round, and any of it without the flag, are refused.
    #[test]
    fn a_device_needs_its_supply_and_its_range() {
        let with_battery = MODEL
            .replace(
                "    - type thermal_mass:",
                "    - type battery:\n        - component: battery\n          \
                 capacity: \"1 Ah\"\n          charge: \"0.5\"\n          \
                 empty: \"24 V\"\n          full: \"32 V\"\n          \
                 resistance: \"0.1 ohm\"\n    - type bus:\n        \
                 - component: bus\n    - type thermal_mass:",
            )
            .replace(
                "  connections:\n",
                "  connections:\n    - from: bus.current\n      \
                 to: battery.offered\n",
            );
        let file = |sensor: &str| {
            let mut file = joined(sensor, HEATER_1, HEATER_2);
            file.world = Some(
                WorldSection::parse(&with_battery).expect("the model parses"),
            );
            file
        };
        let needs = "powered_by: battery.voltage\nmin_voltage: \"22 V\"\n\
                     at: zone\nmin_temp: \"250 K\"";
        let refused = file(needs).resolve(&handlers()).unwrap_err().to_string();
        assert!(
            refused.contains("powered_by")
                && refused.contains(crate::node::physical::provisional::FLAG),
            "{refused}"
        );

        crate::node::physical::provisional::allow_on_this_thread();
        let resolved = file(needs).resolve(&handlers()).expect("it reads");
        assert_eq!(
            resolved[0].depends,
            Depends {
                supply: Some((
                    At::parse("t", "battery.voltage").unwrap(),
                    22.0
                )),
                temperature: Some((
                    At::parse("t", "zone.temperature").unwrap(),
                    250.0,
                    f64::INFINITY
                )),
            }
        );
        for (said, why) in [
            ("powered_by: battery.voltage", "min_voltage, the least"),
            ("min_voltage: \"22 V\"", "powered_by, what it runs from"),
            (
                "powered_by: heater_1.current\nmin_voltage: \"22 V\"",
                "not a voltage",
            ),
            ("at: zone", "states no min_temp or max_temp"),
            ("max_temp: \"350 K\"", "at, the thermal mass"),
            ("at: heater_1\nmax_temp: \"350 K\"", "not a thermal_mass"),
            (
                "at: zone\nmin_temp: \"350 K\"\nmax_temp: \"250 K\"",
                "not below max_temp",
            ),
        ] {
            let sensor = format!("{SENSOR}\n{said}");
            let err =
                file(&sensor).resolve(&handlers()).unwrap_err().to_string();
            assert!(err.contains(why), "{said:?}: {why:?} not in: {err}");
        }
    }
}
