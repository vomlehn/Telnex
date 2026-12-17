//! The rules of a link: a serial line, an I2C bus, a SPI peripheral.
//!
//! What terms each kind of link takes, which of them it must be told, what each
//! means, and which belong to another kind. A node of a configuration states
//! them as its attributes -- see `crate::graph::reach`, which gathers them and
//! asks `types::kind_of_terms`, the only caller -- and the rules are here,
//! once, rather than beside each file format that can state them.
//!
//! There was a second file format that stated them: an endpoint
//! configuration, with a general section, groups of endpoints, and the
//! endpoints in them. It described the same devices in other words, this
//! module parsed it, and the rules were reachable only through it. It is
//! gone; a device states what an endpoint and its group stated between them.
//! What is left here is the part that was never about the file: the terms
//! (`LinkTerms`), what they mean once settled ([`GroupKind`] and the
//! per-kind parameters), where a device is reached ([`EndpointLocation`]),
//! and the scalar spellings a file may use ([`Scalar`]).
//!
//! The syntax a tcspecial configuration states them in is specified in
//! `docs/tcspecial-design.rst`, under "Device Configuration Files".

use std::fmt;
use tcsos::time::Duration;

use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::node::device::can::CanParams;
use crate::node::device::gpio::GpioParams;
use crate::node::device::i2c::I2cParams;
use crate::node::device::iio::IioParams;
use crate::node::device::rpmsg::RpmsgParams;
use crate::node::device::serial::SerialParams;
use crate::node::device::spi::SpiParams;

// The per-kind types are named from here as well as from their own files, so
// that a reader of a configuration document reaches everything it can hold
// through the module that parses it.
pub use crate::node::device::can::CanParams as CanGroupParams;
pub use crate::node::device::gpio::GpioParams as GpioGroupParams;
pub use crate::node::device::i2c::I2cParams as I2cGroupParams;
pub use crate::node::device::iio::IioParams as IioGroupParams;
pub use crate::node::device::rpmsg::RpmsgParams as RpmsgGroupParams;
pub use crate::node::device::serial::rs485::Rs485Params;
pub use crate::node::device::serial::{ByteLength, StopBits};
pub use crate::node::device::spi::{BitOrder, BitsPerWord, CsActive, SpiMode};
use crate::types::{
    BluetoothConfig, CanConfig, EndpointConfig, EvdevConfig, GpioConfig,
    I2cConfig, IioConfig, PhcConfig, RpmsgConfig, SerialConfig, SpiConfig,
    UsbConfig, V4l2Config,
};
use crate::TcsError;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// What can be wrong with the terms a device gave its link.
///
/// Parse errors come from the format's own reader; everything else is a rule
/// this module enforces after a syntactically valid file has been read.
#[derive(Error, Debug)]
pub enum EndpointConfigError {
    #[error("device \"{group}\", on a {kind} link, has no {field}")]
    MissingGroupField {
        group: String,
        kind: &'static str,
        field: &'static str,
    },

    #[error(
        "device \"{group}\" is on a {kind} link, so {field} does not apply to \
         it"
    )]
    UnusedGroupField {
        group: String,
        kind: &'static str,
        field: &'static str,
    },

    #[error("device \"{0}\": a stream section must give max_length")]
    StreamMissingMaxLength(String),

    #[error(
        "device \"{0}\": a line must say where a read of it ends: give \
         read_timeout, terminators or length_prefix. To read max_length bytes \
         at a time with none of them, say read_timeout: none"
    )]
    StreamNeedsTimeoutOrTerminators(String),

    #[error(
        "device \"{0}\": length_prefix and terminators cannot both end a \
         read: a terminator byte can be part of a frame whose length was \
         given. Remove one"
    )]
    StreamPrefixAndTerminators(String),

    #[error(
        "device \"{0}\": a line with a length_prefix must also say \
         read_timeout, as a length of time or as none. A timeout is what puts \
         the reads back in step after a byte is lost; none says there is to be \
         no such recovery"
    )]
    StreamPrefixNeedsTimeout(String),

    #[error(
        "device \"{0}\": terminators is empty, which names no terminator: \
         leave it out, \
         or give at least one, as \"\\r\\n\" or [03]"
    )]
    StreamEmptyTerminators(String),

    #[error("device \"{group}\": {message}")]
    BadGroupValue { group: String, message: String },
}

/// The answer to asking the rules about a link.
pub type EndpointConfigResult<T> = Result<T, EndpointConfigError>;

impl From<EndpointConfigError> for TcsError {
    fn from(e: EndpointConfigError) -> Self {
        TcsError::Config(e.to_string())
    }
}

// ---------------------------------------------------------------------------
// Domain types -- what a caller gets back
// ---------------------------------------------------------------------------

/// Works out what tcspecial opens to reach a device, from where it is and
/// what kind of link it is on.
///
/// The same two facts whichever language described the device: a device
/// configuration states them as attributes of one device, and an endpoint
/// configuration splits them between an endpoint and its group.
///
/// # Arguments
///
/// * `what`     - The device's name, for the complaints.
/// * `location` - Where the device is.
/// * `kind`     - The kind of link it is on, with that kind's terms.
///
/// # Returns
///
/// The endpoint tcspecial opens.
///
/// # Errors
///
/// A message naming the device when the location is not one the kind of
/// link puts a device at, such as a device file for a CAN device.
pub(crate) fn endpoint_of(
    what: &str,
    location: &EndpointLocation,
    kind: &GroupKind,
) -> Result<EndpointConfig, String> {
    match location {
        EndpointLocation::I2c { bus, address } => match kind {
            GroupKind::I2c(i2c) => Ok(EndpointConfig::I2c(I2cConfig {
                bus: bus.clone(),
                address: *address,
                ten_bit: i2c.ten_bit,
                pec: i2c.pec,
                setup: Vec::new(),
                reads: Vec::new(),
            })),
            // Only an I2C group gives an endpoint a bus and an address, so
            // this is unreachable through the parser; an error rather than a
            // panic, because a library should not bring a caller down.
            _ => Err(format!(
                "\"{what}\" is on a bus, which a {} link does not put it on",
                kind.type_name()
            )),
        },
        // A synchronous line, which the kernel drives as a network interface:
        // the interface is the whole of where it is, there being no address
        // on it -- a frame carries none, so one line is one device.
        EndpointLocation::Interface { interface } => match kind {
            GroupKind::Hdlc(hdlc) => {
                Ok(EndpointConfig::Hdlc(crate::types::HdlcConfig {
                    interface: interface.clone(),
                    standard: hdlc.standard,
                    clock_type: hdlc.clock_type,
                    clock_rate: hdlc.clock_rate,
                    loopback: hdlc.loopback,
                    encoding: hdlc.encoding,
                    frame_check: hdlc.frame_check,
                }))
            }
            // Only an hdlc device is located by an interface alone, so this
            // is unreachable through the parser; an error rather than a
            // panic, for the reason the arms below give.
            _ => Err(format!(
                "\"{what}\" is on an interface, which a {} link does not put \
                 it on",
                kind.type_name()
            )),
        },
        EndpointLocation::Can { interface, can_id } => match kind {
            GroupKind::Can(can) => Ok(EndpointConfig::Can(CanConfig {
                interface: interface.clone(),
                can_id: *can_id,
                fd: can.fd,
                loopback: can.loopback,
            })),
            // Only a CAN device is located on an interface, so this is
            // unreachable through the parser; an error rather than a panic,
            // for the reason the bus arm above gives.
            _ => Err(format!(
                "\"{what}\" is on a CAN interface, which a {} link does not \
                 put it on",
                kind.type_name()
            )),
        },
        // Every kind but a network address is located by a device node, and
        // which kind it is decides what else goes with it. They used all to
        // become a plain Device, which opened the right file and then talked
        // to it as though it had no terms of its own: a serial line at
        // whatever rate the port was last left at, a SPI peripheral at
        // whatever mode.
        EndpointLocation::Path { path } => match kind {
            GroupKind::Serial(serial) => {
                Ok(EndpointConfig::Serial(SerialConfig {
                    path: path.clone(),
                    datarate: serial.datarate,
                    stop_bits: serial.stop_bits,
                    parity: serial.parity,
                    byte_length: serial.byte_length.bits(),
                    rs485: serial.rs485,
                }))
            }
            GroupKind::Spi(spi) => Ok(EndpointConfig::Spi(SpiConfig {
                path: path.clone(),
                max_speed: spi.max_speed,
                mode: spi.mode,
                bits_per_word: spi.bits_per_word.bits(),
                bit_order: spi.bit_order,
                cs_active: spi.cs_active,
            })),
            // An I2C group's endpoints carry a bus and an address, which the
            // parser requires of them, so a device node alone in one is a
            // shape it cannot produce. A CAN device is on an interface and
            // not a path at all, for the same reason.
            GroupKind::I2c(_) => Err(format!(
                "\"{what}\" names a device file alone, but a device on an I2C \
                 bus needs the bus and the address on it"
            )),
            GroupKind::Iio(_) => {
                Ok(EndpointConfig::Iio(IioConfig { path: path.clone() }))
            }
            // Its axes are a record list of the node's, read onto it with
            // the path: see `crate::graph::reach`.
            GroupKind::Evdev(_) => Ok(EndpointConfig::Evdev(EvdevConfig {
                path: path.clone(),
                axes: Vec::new(),
            })),
            GroupKind::Phc(_) => {
                Ok(EndpointConfig::Phc(PhcConfig { path: path.clone() }))
            }
            // Its frame's terms are attributes of the node's own, read onto
            // it with the path: see `crate::graph::reach`.
            GroupKind::V4l2(_) => Ok(EndpointConfig::V4l2(V4l2Config {
                path: path.clone(),
                width: 0,
                height: 0,
                pixel_format: String::new(),
                buffers: crate::node::device::v4l2::BUFFERS_DEFAULT,
            })),
            GroupKind::Gpio(gpio) => Ok(EndpointConfig::Gpio(GpioConfig {
                kind: gpio.kind,
                path: path.clone(),
                inputs: gpio.inputs.clone(),
                outputs: gpio.outputs.clone(),
                bias: gpio.bias,
                debounce: gpio.debounce,
                state_interval: gpio.state_interval,
                sim_address: None,
            })),
            GroupKind::Rpmsg(rpmsg) => Ok(EndpointConfig::Rpmsg(RpmsgConfig {
                path: path.clone(),
                service: rpmsg.service.clone(),
                max_message_bytes: rpmsg.max_message_bytes,
            })),
            GroupKind::Can(_) => Err(format!(
                "\"{what}\" names a device file, but a CAN device is on an \
                 interface and the identifier its frames carry"
            )),
            // A synchronous line is a network interface and not a device
            // file, for the reason a CAN controller is not one.
            GroupKind::Hdlc(_) => Err(format!(
                "\"{what}\" names a device file, but a synchronous line is a \
                 network interface: say interface, not path"
            )),
            // A USB device is found by its IDs, for the reason given at
            // `EndpointLocation::Usb`.
            GroupKind::Usb(_) => Err(format!(
                "\"{what}\" names a device file, but a usb device is found by \
                 its IDs: say vendor and product, not path"
            )),
            // A Bluetooth sensor is found by its address, for the reason
            // given at `EndpointLocation::Bluetooth`.
            GroupKind::Bluetooth(_) => Err(format!(
                "\"{what}\" names a device file, but a bluetooth device is \
                 found by its address: say adapter, address and \
                 address_type, not path"
            )),
        },
        // Its USB endpoints are attributes of the node's own, read onto it
        // with its IDs: see `crate::graph::reach`.
        EndpointLocation::Usb {
            vendor,
            product,
            serial,
        } => match kind {
            GroupKind::Usb(_) => Ok(EndpointConfig::Usb(UsbConfig {
                vendor: *vendor,
                product: *product,
                serial: serial.clone(),
                in_endpoint: None,
                out_endpoint: None,
                in_transfer: 0,
            })),
            // Only a usb device is located by IDs, so this is unreachable
            // through the parser; an error rather than a panic, for the
            // reason the bus arm above gives.
            _ => Err(format!(
                "\"{what}\" is found by USB IDs, which a {} link does not \
                 find it by",
                kind.type_name()
            )),
        },
        EndpointLocation::Bluetooth {
            adapter,
            address,
            random,
        } => match kind {
            GroupKind::Bluetooth(bt) => {
                Ok(EndpointConfig::Bluetooth(BluetoothConfig {
                    adapter: adapter.clone(),
                    address: *address,
                    random: *random,
                    service: bt.service,
                    characteristic: bt.characteristic,
                    notify: bt.notify,
                    duplicates: bt.duplicates,
                    read: false,
                    write: false,
                }))
            }
            // Only a bluetooth device is located by a device address, so
            // this is unreachable through the parser; an error rather than
            // a panic, for the reason the bus arm above gives.
            _ => Err(format!(
                "\"{what}\" is found by a Bluetooth device address, which a \
                 {} link does not find it by",
                kind.type_name()
            )),
        },
    }
}

/// Per-type group attributes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum GroupKind {
    Serial(SerialParams),
    I2c(I2cParams),
    Spi(SpiParams),
    /// See [`crate::node::device::can`].
    Can(CanParams),
    /// See [`crate::node::device::iio`].
    Iio(IioParams),
    /// See [`crate::node::device::evdev`].
    Evdev(crate::node::device::evdev::EvdevParams),
    /// See [`crate::node::device::phc`].
    Phc(crate::node::device::phc::PhcParams),
    /// See [`crate::node::device::v4l2`].
    V4l2(crate::node::device::v4l2::V4l2Params),
    /// See [`crate::node::device::usb`].
    Usb(crate::node::device::usb::UsbParams),
    /// See [`crate::node::device::bluetooth`].
    Bluetooth(crate::node::device::bluetooth::BluetoothParams),
    /// Experimental; see [`crate::node::device::rpmsg`].
    Rpmsg(RpmsgParams),
    /// See [`crate::node::device::gpio`].
    Gpio(GpioParams),
    /// Experimental; see [`crate::node::device::hdlc`].
    Hdlc(crate::node::device::hdlc::HdlcParams),
}

impl GroupKind {
    /// Names this type as a configuration file does.
    ///
    /// # Returns
    ///
    /// The type's name, such as `serial` or `i2c`.
    pub fn type_name(&self) -> &'static str {
        match self {
            GroupKind::Serial(_) => "serial",
            GroupKind::I2c(_) => "i2c",
            GroupKind::Spi(_) => "spi",
            GroupKind::Can(_) => "can",
            GroupKind::Iio(_) => "iio",
            GroupKind::Evdev(_) => "evdev",
            GroupKind::Phc(_) => "phc",
            GroupKind::V4l2(_) => "v4l2",
            GroupKind::Usb(_) => "usb",
            GroupKind::Bluetooth(_) => "bluetooth",
            GroupKind::Rpmsg(_) => "rpmsg",
            GroupKind::Gpio(gpio) => gpio.kind.type_name(),
            GroupKind::Hdlc(_) => "hdlc",
        }
    }

    /// Gives the stream device protocol attributes, if this group has them.
    ///
    /// # Returns
    ///
    /// The attributes, or `None` for the bus types: a master clocks exactly
    /// as many bytes as it asks for, so a transfer is already bounded and
    /// needs no rule for where a read ends.
    pub fn stream(&self) -> Option<&StreamParams> {
        match self {
            GroupKind::Serial(s) => Some(&s.stream),
            GroupKind::I2c(_)
            | GroupKind::Spi(_)
            | GroupKind::Can(_)
            | GroupKind::Iio(_)
            | GroupKind::Evdev(_)
            | GroupKind::Phc(_)
            | GroupKind::V4l2(_)
            | GroupKind::Usb(_)
            | GroupKind::Bluetooth(_)
            | GroupKind::Rpmsg(_)
            | GroupKind::Gpio(_)
            | GroupKind::Hdlc(_) => None,
        }
    }
}

/// Where one read of a stream device protocol ends.
///
/// `max_length` always bounds a read. A read also ends on whichever of the
/// other conditions the file supplied, and at least one of them was
/// supplied: a file giving none is rejected, because it would describe a
/// read with no way to end but filling the buffer -- which is a real intent,
/// but one a file must state by giving `read_timeout: none`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamParams {
    /// Longest payload one read may deliver, in bytes. Always present.
    pub max_length: u32,
    /// How long a read waits, or `None` for a read that does not time out.
    pub timeout: Option<Duration>,
    /// The sequences of bytes that each end a read, where it arrives whole.
    /// Empty when the file gave no terminators.
    pub terminators: Vec<Vec<u8>>,
    /// The length a read's first bytes give it, or `None` for a line whose
    /// reads say nothing of their own length. Never beside terminators.
    pub length_prefix: Option<LengthPrefix>,
}

impl StreamParams {
    /// Whether a read of this stream ends only on filling `max_length`.
    ///
    /// True exactly for the file that said `read_timeout: none` and gave
    /// nothing else -- the "hand me this many bytes at a time" case.
    pub fn is_fixed_length(&self) -> bool {
        self.timeout.is_none()
            && self.terminators.is_empty()
            && self.length_prefix.is_none()
    }
}

/// How a read's first bytes give its length.
///
/// The length counts the bytes after the prefix, not the prefix itself, and
/// the read that is delivered is the whole of it, prefix and all -- as a
/// read ended by a terminator keeps its terminator. Five shapes and no
/// more: a fixed list a file names one of is a list a reader can check,
/// where a width, an order and an offset stated separately would be three
/// things to get wrong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum LengthPrefix {
    /// One byte.
    U8,
    /// Two bytes, the more significant first.
    U16Be,
    /// Two bytes, the less significant first.
    U16Le,
    /// Four bytes, the most significant first.
    U32Be,
    /// Four bytes, the least significant first.
    U32Le,
}

impl LengthPrefix {
    /// Every prefix, in the order the documentation gives them.
    pub const ALL: [LengthPrefix; 5] = [
        LengthPrefix::U8,
        LengthPrefix::U16Be,
        LengthPrefix::U16Le,
        LengthPrefix::U32Be,
        LengthPrefix::U32Le,
    ];

    /// Spells this prefix as a configuration file does.
    ///
    /// # Returns
    ///
    /// `u8`, `u16be` or `u16le`.
    pub fn as_str(self) -> &'static str {
        match self {
            LengthPrefix::U8 => "u8",
            LengthPrefix::U16Be => "u16be",
            LengthPrefix::U16Le => "u16le",
            LengthPrefix::U32Be => "u32be",
            LengthPrefix::U32Le => "u32le",
        }
    }

    /// Says how many bytes the prefix is.
    ///
    /// # Returns
    ///
    /// The prefix's width in bytes.
    pub fn width(self) -> usize {
        match self {
            LengthPrefix::U8 => 1,
            LengthPrefix::U16Be | LengthPrefix::U16Le => 2,
            LengthPrefix::U32Be | LengthPrefix::U32Le => 4,
        }
    }

    /// Reads the length a prefix gives.
    ///
    /// # Arguments
    ///
    /// * `bytes` - The frame so far, holding at least
    ///             [`LengthPrefix::width`] bytes.
    ///
    /// # Returns
    ///
    /// The length the prefix gives.
    ///
    /// # Panics
    ///
    /// If `bytes` is shorter than the prefix.
    pub fn length(self, bytes: &[u8]) -> usize {
        match self {
            LengthPrefix::U8 => bytes[0] as usize,
            LengthPrefix::U16Be => {
                u16::from_be_bytes([bytes[0], bytes[1]]) as usize
            }
            LengthPrefix::U16Le => {
                u16::from_le_bytes([bytes[0], bytes[1]]) as usize
            }
            // Saturating where a usize is narrower than four bytes: a frame
            // that long is longer than any max_length, and is refused as one.
            LengthPrefix::U32Be => usize::try_from(u32::from_be_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3],
            ]))
            .unwrap_or(usize::MAX),
            LengthPrefix::U32Le => usize::try_from(u32::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3],
            ]))
            .unwrap_or(usize::MAX),
        }
    }
}

impl fmt::Display for LengthPrefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What locates one endpoint of a group, and so distinguishes it from the
/// others: a device name, a network address, or, on a bus that addresses its
/// devices, the address of the device on that bus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum EndpointLocation {
    /// A path in the filesystem, whatever is at the end of it: a serial port,
    /// a SPI device node, a plain device, or a Unix-domain socket.
    ///
    /// Not named `Device`, which is one *kind* of endpoint: this is how an
    /// endpoint is located rather than what it is, and four of the five kinds
    /// are located this way. Which kind it turns out to be follows from the
    /// group it is in -- a path in a serial group is a line, the same path in
    /// a SPI group is a peripheral -- and a SPI device node needs no address
    /// beside it because it names the bus and the chip select together.
    Path { path: String },
    /// A bus device and the address of one device on that bus.
    ///
    /// Both are needed because two endpoints of one I2C group commonly sit
    /// on the same bus and differ only in which device the master addresses.
    I2c { bus: String, address: u16 },
    /// A network interface, and nothing else.
    ///
    /// For a synchronous serial line, which Linux drives as a network
    /// interface. One interface is one device: a raw HDLC frame carries no
    /// address, so there is nothing to tell two devices on one line apart --
    /// which is what makes this different from a CAN interface. Experimental;
    /// see [`crate::node::device::hdlc`].
    Interface { interface: String },
    /// A CAN interface and the identifier a device's frames carry.
    ///
    /// An interface rather than a path: a CAN controller is a network
    /// interface, not a device file. Both are needed for the reason an I2C
    /// device needs both -- several devices commonly share one bus and
    /// differ only in the identifier. See [`crate::node::device::can`].
    Can { interface: String, can_id: u32 },
    /// A USB device's IDs, and its serial number where one is given.
    ///
    /// Not a path: the bus and device numbers usbfs names a device by
    /// change each time it is plugged in, and its IDs do not. See
    /// [`crate::node::device::usb`].
    Usb {
        vendor: u16,
        product: u16,
        serial: Option<String>,
    },
    /// A Bluetooth sensor's adapter, device address and the address's type.
    ///
    /// Not a path: a Bluetooth sensor has no device file, and is reached
    /// through a socket. See [`crate::node::device::bluetooth`].
    Bluetooth {
        adapter: String,
        address: [u8; 6],
        random: bool,
    },
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Wire types -- one set, both formats
// ---------------------------------------------------------------------------

/// The terms of a link, as a device and the group it names state them
/// between them.
///
/// One struct for every kind, each kind reading the ones that are its own and
/// refusing the ones that are not -- which is how a term written on the wrong
/// kind of device is reported rather than ignored. The terms arrive as text
/// [`Scalar`]s because a file may spell a number in decimal or hexadecimal
/// and a flag as a word; what each means is settled by the rules for the
/// kind.
///
/// It was a wire type once: an endpoint configuration file deserialized
/// straight into it, which is why every field carried an XML `@` alias and a
/// hyphenated spelling beside its own. Nothing deserializes into it now -- a
/// configuration has its own shape, and `crate::graph::reach` fills this in
/// from a node's attributes -- so the aliases are gone and so is the name.
#[derive(Debug, Default)]
pub(crate) struct LinkTerms {
    // A line.
    pub(crate) datarate: Option<Scalar>,
    pub(crate) stop_bits: Option<Scalar>,
    /// A parity per character on an asynchronous line, and the frame check on
    /// a synchronous one: the kernel calls both a line's parity.
    pub(crate) parity: Option<Scalar>,
    /// Whose clock a synchronous line's bits are on, how they are carried,
    /// what checks a frame, how fast this end clocks them, and which
    /// electrical standard the port is wired as: an hdlc node's, every one.
    /// See [`crate::node::device::hdlc`].
    pub(crate) clock_type: Option<Scalar>,
    pub(crate) encoding: Option<Scalar>,
    pub(crate) frame_check: Option<Scalar>,
    pub(crate) clock_rate: Option<Scalar>,
    pub(crate) standard: Option<Scalar>,
    pub(crate) loopback: Option<Scalar>,
    pub(crate) byte_length: Option<Scalar>,
    /// Which protocol a network device speaks, which no link has: here so
    /// that a link stating one is told so.
    pub(crate) protocol: Option<String>,
    // A bus.
    pub(crate) ten_bit: Option<Scalar>,
    pub(crate) pec: Option<Scalar>,
    pub(crate) retries: Option<Scalar>,
    pub(crate) timeout: Option<Scalar>,
    // A peripheral on one.
    pub(crate) max_speed: Option<Scalar>,
    /// Which of the four SPI modes a peripheral is clocked in.
    ///
    /// Named `spi_mode` because a device already has a `mode` -- whether it
    /// sends on its own or on a trigger -- and one word cannot mean both.
    pub(crate) spi_mode: Option<Scalar>,
    pub(crate) bits_per_word: Option<Scalar>,
    pub(crate) bit_order: Option<Scalar>,
    pub(crate) cs_active: Option<Scalar>,
    /// Where one read of a line ends. A line's alone: see
    /// [`GroupKind::stream`].
    pub(crate) stream: Option<StreamTerms>,
    /// Whether a start-stop line is a half-duplex RS-485 bus, and what its
    /// turnaround is; see [`crate::node::device::serial::rs485`].
    pub(crate) rs485: Option<Scalar>,
    pub(crate) rs485_rts_on_send: Option<Scalar>,
    pub(crate) rs485_delay_before_send: Option<Scalar>,
    pub(crate) rs485_delay_after_send: Option<Scalar>,
    /// Bits per second on a CAN bus, and whether its frames are CAN FD; see
    /// [`crate::node::device::can`].
    pub(crate) can_fd: Option<Scalar>,
    /// Which rpmsg channel a device is, and how much one message carries;
    /// see [`crate::node::device::rpmsg`]. `service` is also the service a
    /// Bluetooth sensor's value is in, by its UUID.
    pub(crate) service: Option<Scalar>,
    pub(crate) max_message_bytes: Option<Scalar>,
    /// Which characteristic of a Bluetooth sensor a device is, whether it
    /// is notified, and what a UUID naming two means; see
    /// [`crate::node::device::bluetooth`].
    pub(crate) characteristic: Option<Scalar>,
    pub(crate) notify: Option<Scalar>,
    pub(crate) duplicate_uuid: Option<Scalar>,
    /// Which discrete lines a node watches or drives, and how; see
    /// [`crate::node::device::gpio`].
    pub(crate) lines: Option<Scalar>,
    pub(crate) edge: Option<Scalar>,
    pub(crate) bias: Option<Scalar>,
    pub(crate) debounce: Option<Scalar>,
    /// How often the current level of every line is reported, where the file
    /// asks for it; see [`crate::node::device::gpio`].
    pub(crate) state_interval: Option<Scalar>,
    /// Whether a set of discrete lines is read or driven, which its type
    /// says now: kept so that a file still saying it is told so. See
    /// `node::device::gpio::Kind`.
    pub(crate) direction: Option<Scalar>,
}

/// Where one read of a line ends, as a file states it.
#[derive(Debug)]
pub(crate) struct StreamTerms {
    pub(crate) max_length: Option<Scalar>,
    pub(crate) timeout: Option<Scalar>,
    /// Each terminator, as [`crate::trigger::sequences_of`] reads them: the
    /// alternatives joined by commas, which is how the reader of a node
    /// gathers a list of them -- see `crate::graph::NodeFile`.
    pub(crate) terminators: Option<Scalar>,
    pub(crate) length_prefix: Option<Scalar>,
}

// ---------------------------------------------------------------------------
// Shapes that differ between the two formats
// ---------------------------------------------------------------------------

/// A scalar as the file spelled it.
///
/// Every value in an XML attribute is text, and YAML distinguishes numbers
/// from strings, so a field that is conceptually a number arrives as either.
/// Both are kept as text and parsed by the rule for that field, which gives
/// one spelling of each rule and one wording of each error.
#[derive(Debug, Clone)]
pub struct Scalar(String);

impl Scalar {
    /// A scalar as a file would have spelled it.
    ///
    /// For the rules' own tests, which ask a rule what it makes of a term
    /// without a file to put it in -- and for anything building a
    /// configuration rather than reading one.
    pub fn of(text: impl Into<String>) -> Self {
        Scalar(text.into())
    }

    /// The text, as written: not trimmed, so that a value with a space
    /// around it is refused by the rule for its field rather than read as
    /// though the space were not there. The configuration readers refuse
    /// one before it gets here (`graph::handler::untrimmed`).
    ///
    /// Public because a node's attributes are these, and a node's attributes
    /// are public: a caller handed a `Graph` has to be able to read what a
    /// node says about itself.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Compared and written out as the text it holds.
///
/// A device configuration carries these, and a device configuration is
/// compared against another spelling of itself and written back out for the
/// configuration digest. Two files that spell one number differently --
/// `0x1E` and `30` -- are two different texts here and so digest
/// differently, which is the price of a rule that reads a value by the rule
/// for its own field rather than by its syntax.
impl PartialEq for Scalar {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Serialize for Scalar {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Scalar {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;

        impl<'de> Visitor<'de> for V {
            type Value = Scalar;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a number or a string")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Scalar, E> {
                Ok(Scalar(v.to_string()))
            }

            /// An XML element with text in it.
            ///
            /// A value given as an XML attribute arrives as a string, and one
            /// given as a child element arrives as a map of one entry whose
            /// value is the text -- `$text`, as quick-xml spells it. The
            /// device configuration language writes every value as a child
            /// element, so this is the form it comes in there; the endpoint
            /// language wrote them as attributes, which is why this was not
            /// needed before.
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Scalar, A::Error> {
                let mut text: Option<String> = None;
                while let Some((_, value)) =
                    map.next_entry::<String, String>()?
                {
                    text = Some(value);
                }
                text.map(Scalar).ok_or_else(|| {
                    de::Error::custom("an element with no value in it")
                })
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Scalar, E> {
                Ok(Scalar(v.to_string()))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Scalar, E> {
                Ok(Scalar(v.to_string()))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Scalar, E> {
                Ok(Scalar(v.to_string()))
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Scalar, E> {
                // Reached only by a YAML 1.1 reader folding yes/no/on/off to
                // a boolean. Put it back as written so the field's own parser
                // reports it.
                Ok(Scalar(v.to_string()))
            }

            /// A key with nothing after it: `own_port:`, and nothing else
            /// on the line.
            ///
            /// Read as no value at all, which is what it says and what the
            /// rules already make of an empty one -- absent and empty mean the
            /// same thing throughout this project, so the one spelling a
            /// person would write is the one a reader should accept. It is
            /// also what the editor writes for a question nobody has answered
            /// yet: a form with `""` in every blank says somebody typed two
            /// quotation marks.
            fn visit_unit<E: de::Error>(self) -> Result<Scalar, E> {
                Ok(Scalar(String::new()))
            }

            /// And the same thing where the reader offers it as an absent
            /// option rather than as a unit.
            fn visit_none<E: de::Error>(self) -> Result<Scalar, E> {
                Ok(Scalar(String::new()))
            }
        }

        d.deserialize_any(V)
    }
}

// ---------------------------------------------------------------------------
// Validation -- wire types to domain types
// ---------------------------------------------------------------------------

/// Applies the rules governing a stream section.
///
/// # Arguments
///
/// * `group` - The group's name, for the messages.
/// * `s`     - The stream terms as the file states them.
///
/// # Returns
///
/// The stream's settings.
///
/// # Errors
///
/// A missing or zero `max_length`; a timeout or terminator that does not
/// read, or a terminator longer than `max_length`; a length prefix that
/// does not read, comes with terminators or without a timeout, or does not
/// fit in `max_length`; and a stream with no condition to end a read.
pub(crate) fn validate_stream(
    group: &str,
    s: StreamTerms,
) -> EndpointConfigResult<StreamParams> {
    // 1. max_length is required.
    let max_length = s.max_length.as_ref().ok_or_else(|| {
        EndpointConfigError::StreamMissingMaxLength(group.to_string())
    })?;
    let max_length = parse_u32(group, "max_length", max_length)?;
    if max_length == 0 {
        return Err(bad(group, "max_length must be greater than zero"));
    }

    // 2. A timeout is either a duration or the word "none", which says
    //    explicitly that a read does not time out.
    let timeout = match s.timeout.as_ref() {
        Some(t) => Some(parse_timeout(group, t)?),
        None => None,
    };

    // 3. Terminators, if given, are each one or more bytes, in the notation
    //    a trigger is written in, and each fits in a read: one longer than
    //    max_length could never arrive whole in one, and so would never end
    //    anything.
    let terminators = match s.terminators.as_ref() {
        Some(list) => {
            if list.as_str().is_empty() {
                return Err(EndpointConfigError::StreamEmptyTerminators(
                    group.to_string(),
                ));
            }
            let each = crate::trigger::sequences_of(
                &crate::trigger::TERMINATOR,
                list.as_str(),
            )
            .map_err(|why| bad(group, &format!("terminators: {why}")))?;
            if let Some(long) =
                each.iter().find(|t| t.len() > max_length as usize)
            {
                return Err(bad(
                    group,
                    &format!(
                        "the terminator {} is {} bytes, more than max_length \
                         {max_length}: a read could never hold it, so it would \
                         end none",
                        crate::trigger::trigger_as_written(long),
                        long.len()
                    ),
                ));
            }
            Some(each)
        }
        None => None,
    };

    // 4. A length prefix is one of the shapes there are, and fits in a read
    //    with room to spare for nothing: max_length below the prefix's width
    //    could never hold even the prefix of a frame.
    let length_prefix = match s.length_prefix.as_ref() {
        Some(p) => Some(parse_length_prefix(group, p)?),
        None => None,
    };
    if let Some(prefix) = length_prefix {
        // Terminators are looked for in every byte, and a frame whose
        // length was given carries any byte in its body: the two would end
        // a read in different places, and which one won would depend on the
        // data.
        if terminators.is_some() {
            return Err(EndpointConfigError::StreamPrefixAndTerminators(
                group.to_string(),
            ));
        }
        // One lost byte puts every later prefix in the wrong place, and
        // nothing in the bytes says so. A timeout is what ends a frame that
        // never finishes and starts the next one afresh; a file that wants
        // no such recovery says read_timeout: none, so that leaving it out
        // is not taken for saying so.
        if timeout.is_none() {
            return Err(EndpointConfigError::StreamPrefixNeedsTimeout(
                group.to_string(),
            ));
        }
        if (max_length as usize) < prefix.width() {
            return Err(bad(
                group,
                &format!(
                    "max_length {max_length} cannot hold a length_prefix of \
                     {prefix}, which is {} bytes on its own",
                    prefix.width()
                ),
            ));
        }
    }

    // At least one end condition must have been supplied. Note that
    // `read_timeout: none` counts: it is how a file asks for a read that
    // ends only on max_length, and saying so is what distinguishes that
    // intent from having forgotten to say anything.
    if timeout.is_none() && terminators.is_none() && length_prefix.is_none() {
        return Err(EndpointConfigError::StreamNeedsTimeoutOrTerminators(
            group.to_string(),
        ));
    }

    Ok(StreamParams {
        max_length,
        // Flattened: an omitted timeout and an explicit "none" both mean a
        // read that does not time out. They differ only in whether they
        // satisfy the rule above, which has already been checked.
        timeout: timeout.flatten(),
        terminators: terminators.unwrap_or_default(),
        length_prefix,
    })
}

/// Reads which length prefix a file's word names.
///
/// # Arguments
///
/// * `group` - The group's name, for the message.
/// * `s`     - The `length_prefix` attribute as the file wrote it.
///
/// # Returns
///
/// The prefix.
///
/// # Errors
///
/// [`EndpointConfigError::BadGroupValue`] for a word that names none.
fn parse_length_prefix(
    group: &str,
    s: &Scalar,
) -> EndpointConfigResult<LengthPrefix> {
    let said = s.as_str();
    if let Some(p) = LengthPrefix::ALL.into_iter().find(|p| p.as_str() == said)
    {
        return Ok(p);
    }
    // The words are spelled one way, in lower case, as the rest of a
    // configuration's words are; another case is refused, saying how.
    if let Some(p) = LengthPrefix::ALL
        .into_iter()
        .find(|p| p.as_str().eq_ignore_ascii_case(said))
    {
        return Err(bad(
            group,
            &format!(
                "length_prefix: \"{said}\" must be written in lower case, \
                 as {}",
                p.as_str()
            ),
        ));
    }
    Err(bad(
        group,
        &format!(
            "length_prefix: \"{}\" is not one of u8, u16be, u16le, \
                     u32be or u32le -- one byte, or two or four with the \
                     more or the less significant first",
            s.as_str()
        ),
    ))
}

// ---------------------------------------------------------------------------
// Scalar parsers
// ---------------------------------------------------------------------------

/// Makes the error for a value a group may not have.
///
/// # Arguments
///
/// * `group`   - The group's name.
/// * `message` - What is wrong with the value.
///
/// # Returns
///
/// [`EndpointConfigError::BadGroupValue`].
pub(crate) fn bad(group: &str, message: &str) -> EndpointConfigError {
    EndpointConfigError::BadGroupValue {
        group: group.to_string(),
        message: message.to_string(),
    }
}

/// Requires a group attribute its kind cannot do without.
///
/// # Arguments
///
/// * `group` - The group's name.
/// * `kind`  - The group's kind, as a file names it.
/// * `field` - The attribute's name.
/// * `value` - The attribute, if the file gave it.
///
/// # Returns
///
/// The attribute.
///
/// # Errors
///
/// [`EndpointConfigError::MissingGroupField`] if the file did not give it.
pub(crate) fn require<'a, T>(
    group: &str,
    kind: &'static str,
    field: &'static str,
    value: Option<&'a T>,
) -> EndpointConfigResult<&'a T> {
    value.ok_or(EndpointConfigError::MissingGroupField {
        group: group.to_string(),
        kind,
        field,
    })
}

/// Refuses a group attribute its kind does not use.
///
/// # Arguments
///
/// * `group`   - The group's name.
/// * `kind`    - The group's kind, as a file names it.
/// * `field`   - The attribute's name.
/// * `present` - Whether the file gave it.
///
/// # Returns
///
/// `Ok(())` when it was not given.
///
/// # Errors
///
/// [`EndpointConfigError::UnusedGroupField`] when it was.
fn reject_unused(
    group: &str,
    kind: &'static str,
    field: &'static str,
    present: bool,
) -> EndpointConfigResult<()> {
    if present {
        Err(EndpointConfigError::UnusedGroupField {
            group: group.to_string(),
            kind,
            field,
        })
    } else {
        Ok(())
    }
}

/// Lists every type-specific group attribute, paired with whether the file
/// gave it.
///
/// Listed in one place so that adding an attribute to one type cannot quietly
/// make it accepted by the others.
///
/// # Arguments
///
/// * `g` - The terms as the file states them.
///
/// # Returns
///
/// Each attribute's name and whether it was given.
fn type_specific_fields(g: &LinkTerms) -> [(&'static str, bool); 35] {
    [
        // Serial.
        ("datarate", g.datarate.is_some()),
        // HDLC: a synchronous line.
        ("standard", g.standard.is_some()),
        ("clock_type", g.clock_type.is_some()),
        ("clock_rate", g.clock_rate.is_some()),
        ("encoding", g.encoding.is_some()),
        ("frame_check", g.frame_check.is_some()),
        ("rs485", g.rs485.is_some()),
        ("rs485_rts_on_send", g.rs485_rts_on_send.is_some()),
        (
            "rs485_delay_before_send",
            g.rs485_delay_before_send.is_some(),
        ),
        ("rs485_delay_after_send", g.rs485_delay_after_send.is_some()),
        ("stop_bits", g.stop_bits.is_some()),
        ("parity", g.parity.is_some()),
        ("byte_length", g.byte_length.is_some()),
        // Network.
        ("protocol", g.protocol.is_some()),
        // I2C.
        ("ten_bit", g.ten_bit.is_some()),
        ("pec", g.pec.is_some()),
        ("retries", g.retries.is_some()),
        ("timeout", g.timeout.is_some()),
        // CAN, and the loopback a synchronous line shares the word with.
        ("can_fd", g.can_fd.is_some()),
        ("loopback", g.loopback.is_some()),
        // rpmsg, and Bluetooth, which shares `service`.
        ("service", g.service.is_some()),
        ("max_message_bytes", g.max_message_bytes.is_some()),
        ("characteristic", g.characteristic.is_some()),
        ("notify", g.notify.is_some()),
        ("duplicate_uuid", g.duplicate_uuid.is_some()),
        // GPIO.
        ("lines", g.lines.is_some()),
        ("edge", g.edge.is_some()),
        ("bias", g.bias.is_some()),
        ("debounce", g.debounce.is_some()),
        ("direction", g.direction.is_some()),
        // SPI.
        ("max_speed", g.max_speed.is_some()),
        ("spi_mode", g.spi_mode.is_some()),
        ("bits_per_word", g.bits_per_word.is_some()),
        ("bit_order", g.bit_order.is_some()),
        ("cs_active", g.cs_active.is_some()),
    ]
}

/// Finds a term of a link in these, apart from the ones `own` names.
///
/// For the two kinds that are not on a link -- a network address and a plain
/// device file -- which have no rules of their own to refuse what belongs to
/// another kind. Every other kind refuses them with
/// [`reject_foreign_fields`], and these two were left ignoring them: a
/// device-file node could state a data rate, or a sensor's channels, and be
/// read as one that said nothing of the sort.
///
/// # Arguments
///
/// * `g`   - The terms as the file states them.
/// * `own` - The terms the node's kind takes.
///
/// # Returns
///
/// The name of the first term given that is not the kind's own, or `None`.
pub(crate) fn a_link_term(g: &LinkTerms, own: &[&str]) -> Option<&'static str> {
    type_specific_fields(g)
        .into_iter()
        .find(|(field, present)| *present && !own.contains(field))
        .map(|(field, _)| field)
}

/// Rejects any attribute that belongs to some other type of group.
///
/// An attribute that does not apply is an error rather than being ignored, so
/// that a misspelled or misplaced attribute is reported where it was written.
///
/// # Arguments
///
/// * `group` - The group's name.
/// * `kind`  - The group's kind, as a file names it.
/// * `g`     - The terms as the file states them.
/// * `own`   - The terms the kind takes.
///
/// # Returns
///
/// `Ok(())` when every term given is the kind's own.
///
/// # Errors
///
/// [`EndpointConfigError::UnusedGroupField`] for the first that is not.
pub(crate) fn reject_foreign_fields(
    group: &str,
    kind: &'static str,
    g: &LinkTerms,
    own: &[&str],
) -> EndpointConfigResult<()> {
    for (field, present) in type_specific_fields(g) {
        if present && !own.contains(&field) {
            return reject_unused(group, kind, field, true);
        }
    }
    Ok(())
}

/// Reject a stream section on a bus type, where a transfer is already bounded
/// by the number of bytes the master clocks.
pub(crate) fn reject_stream(
    group: &str,
    kind: &'static str,
    present: bool,
) -> EndpointConfigResult<()> {
    reject_unused(group, kind, "a stream section", present)
}

/// Parse an unsigned value, in whatever way a configuration may write one.
///
/// The grammar is [`crate::whole`]'s and is the same for every integer in
/// every one of these files: decimal, or hexadecimal with an `0x` prefix,
/// underscores allowed among the digits.
pub(crate) fn parse_u32(
    group: &str,
    field: &str,
    s: &Scalar,
) -> EndpointConfigResult<u32> {
    crate::whole::whole_u32(s.as_str())
        .map_err(|why| bad(group, &format!("{field}: {why}")))
}

/// Parses a flag written `true` or `false`, in lower case and nothing else.
///
/// `TRUE` and `False` are refused rather than read: a flag is spelled one
/// way, as `restart` and every other flag in a configuration is, and a
/// reader of the file need not wonder whether the case means something.
///
/// A YAML 1.1 reader folds `yes`, `no`, `on`, and `off` to a boolean before
/// this sees them, and [`Scalar`] puts the result back as `true` or `false`,
/// so those spellings work too without being named here.
///
/// # Arguments
///
/// * `group` - The group's name, for the message.
/// * `field` - The attribute's name, for the message.
/// * `s`     - The attribute, if the file gave it.
///
/// # Returns
///
/// The flag, or `None` when it was not given.
///
/// # Errors
///
/// [`EndpointConfigError::BadGroupValue`] for anything but `true` or
/// `false`.
pub(crate) fn parse_flag(
    group: &str,
    field: &str,
    s: Option<&Scalar>,
) -> EndpointConfigResult<Option<bool>> {
    let Some(s) = s else { return Ok(None) };
    match s.as_str() {
        "true" => Ok(Some(true)),
        "false" => Ok(Some(false)),
        other
            if matches!(
                other.to_ascii_lowercase().as_str(),
                "true" | "false"
            ) =>
        {
            Err(bad(
                group,
                &format!(
                    "{field}: \"{other}\" must be written in lower case, \
                     as {}",
                    other.to_ascii_lowercase()
                ),
            ))
        }
        other => Err(bad(
            group,
            &format!(
                "{field}: \"{other}\" is not true or false; write one of \
                 the two, in lower case"
            ),
        )),
    }
}

/// Parses a timeout: a length of time, or the word `none`.
///
/// Every value [`crate::graph::parse_interval`] takes, in every unit it takes
/// -- that being the one grammar for a length of time in a configuration, so
/// a reader who has learned how a group's interval is written has learned
/// this. There was a second grammar here, narrower by two units and by the
/// decimal fraction, and a configuration could say `1.5 s` in one place and
/// not the other with nothing to say why.
///
/// And the word `none`, which a length of time cannot say: a read that does
/// not time out at all. `Ok(None)` is that word. It is the difference between
/// a timeout and an interval, and the reason the two are different kinds of
/// value rather than one -- see `tcs_cfge::nodes::KINDS`, where an attribute
/// says which it takes.
///
/// Nought is refused, as it is of any interval: a read that times out at once
/// reads nothing, and `none` is the way to ask for a read that is waited out.
///
/// # Arguments
///
/// * `group` - The group's name, for the message.
/// * `s`     - The timeout as the file wrote it.
///
/// # Returns
///
/// The timeout, or `None` for the word `none`.
///
/// # Errors
///
/// [`EndpointConfigError::BadGroupValue`] for anything that is neither an
/// interval [`crate::graph::parse_interval`] takes nor `none`.
pub(crate) fn parse_timeout(
    group: &str,
    s: &Scalar,
) -> EndpointConfigResult<Option<Duration>> {
    let text = s.as_str();
    if text == "none" {
        return Ok(None);
    }
    // One spelling, as every word in a configuration has: see `parse_flag`.
    if text.eq_ignore_ascii_case("none") {
        return Err(bad(
            group,
            &format!(
                "timeout: \"{text}\" must be written in lower case, as none"
            ),
        ));
    }

    crate::graph::parse_interval(text)
        .map(Some)
        .map_err(|why| bad(group, &format!("timeout: {why}, or the word none")))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod a_scalar_of_nothing {
    use super::Scalar;

    /// A key with nothing after it is a value nobody has supplied.
    ///
    /// Which is what the editor writes into a form: every question present and
    /// the answers blank. `""` would read the same and say something else --
    /// that somebody typed two quotation marks -- and the rules make no
    /// distinction anyway, absent and empty meaning the same thing throughout.
    #[test]
    fn a_key_with_nothing_after_it_is_read_as_nothing() {
        #[derive(Debug, serde::Deserialize)]
        struct Said {
            own_port: Option<Scalar>,
            packet_size: Option<Scalar>,
        }

        let said: Said = serde_norway::from_str("own_port:\npacket_size: 4\n")
            .expect("it reads");
        // An optional field never reaches the scalar: the reader answers the
        // Option itself, and nothing is None. Which is the same meaning by a
        // shorter road.
        assert_eq!(said.own_port.as_ref().map(Scalar::as_str), None);
        assert_eq!(said.packet_size.as_ref().map(Scalar::as_str), Some("4"));

        // And a map of them, which is how a node's attributes and a simulated
        // device's settings are read.
        let mut settings: std::collections::BTreeMap<String, Scalar> =
            serde_norway::from_str("drop_percent:\njitter_ms: 20\n")
                .expect("it reads");
        assert_eq!(
            settings
                .remove("drop_percent")
                .map(|s| s.as_str().to_string()),
            Some(String::new())
        );
        assert_eq!(
            settings.remove("jitter_ms").map(|s| s.as_str().to_string()),
            Some("20".to_string())
        );
    }
}

#[cfg(test)]
mod a_flag {
    use super::{parse_flag, Scalar};

    /// A flag is `true` or `false` in lower case; any other case is refused
    /// with a message saying how to write it, and a word that is neither is
    /// refused too.
    #[test]
    fn is_true_or_false_in_lower_case_only() {
        let read = |s: &str| parse_flag("g", "can_fd", Some(&Scalar::of(s)));
        assert_eq!(read("true").expect("it reads"), Some(true));
        assert_eq!(read("false").expect("it reads"), Some(false));
        assert_eq!(parse_flag("g", "can_fd", None).expect("it reads"), None);
        for wrong in ["TRUE", "True", "False", "FALSE"] {
            let why = read(wrong).expect_err(wrong).to_string();
            assert!(
                why.contains("can_fd") && why.contains("lower case"),
                "{wrong}: {why}"
            );
        }
        for wrong in ["", " true", "true ", "1", "treu", "yes"] {
            let why = read(wrong).expect_err(wrong).to_string();
            assert!(why.contains("is not true or false"), "{wrong}: {why}");
        }
    }
}

#[cfg(test)]
mod a_word {
    use super::{parse_length_prefix, parse_timeout, Scalar};

    /// A length prefix's name is read in lower case only, and one in another
    /// case is refused saying how to write it; so is a space around it.
    #[test]
    fn a_length_prefix_is_named_in_lower_case() {
        let read = |s: &str| parse_length_prefix("g", &Scalar::of(s));
        assert!(read("u16be").is_ok());
        for wrong in ["U16BE", "u16BE"] {
            let why = read(wrong).expect_err(wrong).to_string();
            assert!(why.contains("lower case, as u16be"), "{wrong}: {why}");
        }
        for wrong in [" u16be", "u16be "] {
            let why = read(wrong).expect_err(wrong).to_string();
            assert!(why.contains("is not one of"), "{wrong}: {why}");
        }
    }

    /// A timeout of `none` is that word in lower case only; a length of time
    /// is read as written, with no space around it.
    #[test]
    fn a_timeout_of_none_is_in_lower_case() {
        let read = |s: &str| parse_timeout("g", &Scalar::of(s));
        assert_eq!(read("none").expect("it reads"), None);
        assert!(read("5 ms").expect("it reads").is_some());
        for wrong in ["NONE", "None"] {
            let why = read(wrong).expect_err(wrong).to_string();
            assert!(why.contains("lower case, as none"), "{wrong}: {why}");
        }
        for wrong in [" none", "none ", " 5 ms", "5 ms "] {
            assert!(read(wrong).is_err(), "{wrong} was read");
        }
    }
}
