//! Type definitions shared between ground and space software

use serde::{Deserialize, Serialize};

use crate::node::device::hdlc::{ClockType, Encoding, FrameCheck};
use crate::node::device::serial::{Parity, StopBits};
use crate::node::device::spi::{BitOrder, CsActive, SpiMode};
use tcsos::net::SocketAddr;
use tcsos::time::{Duration, SystemTime, UNIX_EPOCH};

/// A time, in microseconds since the UNIX epoch.
///
/// One number, one unit, everywhere a time is carried: in telemetry headers,
/// in a handler's samples and statistics, and in the times a program reads
/// off its own clock. Two ends comparing times, or a log read later, then
/// have nothing to agree about beyond the epoch.
///
/// On the wire it is eight bytes, most significant first, and all ones says
/// the spacecraft could not tell the time; see [`Timestamp::CLOCK_FAULT`].
///
/// Eight bytes because four will not do. Four bytes of microseconds run out
/// 4294.967295 seconds after the epoch -- 1970-01-01 01:11:34 UTC -- so a
/// four-byte field would have overflowed before this software was first
/// written. Eight reach 586524-01-19, which is long enough for anything that
/// flies.
///
/// Microseconds rather than the milliseconds this was. A device that is
/// triggered and read a fraction of a millisecond later is two transfers a
/// millisecond clock stamps with one time, and the ground cannot then tell
/// which happened first; microseconds are finer than any interval here is
/// written in and still leave the range above.
///
/// Before the milliseconds it was a pair -- seconds and nanoseconds within
/// the second -- which is two fields to carry, two to serialize, and two to
/// get wrong: arithmetic on it had to borrow across the second, and the
/// nanoseconds were never shown or read by anything.
#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord,
)]
pub struct Timestamp {
    /// Microseconds since the UNIX epoch, or all ones for a clock that could
    /// not be read: [`Timestamp::CLOCK_FAULT`].
    pub micros: u64,
}

impl std::fmt::Display for Timestamp {
    /// The microseconds, which is what the value is.
    ///
    /// A time of day is [`Timestamp::time_of_day`]; this is for a message
    /// that wants the number -- a test saying which times it bracketed, a log
    /// line that will be read against another program's.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.clock_failed() {
            return write!(f, "no clock");
        }
        write!(f, "{} us", self.micros)
    }
}

impl Timestamp {
    /// What the spacecraft sends when it cannot tell the time: all ones.
    ///
    /// A clock nobody has set, one set to before the epoch, or one reading so
    /// far ahead that the count will not fit. The ground is told that instead
    /// of being given a number, because a time nobody can vouch for looks
    /// exactly like a time somebody can: a log full of 1970 reads as data
    /// from the epoch rather than as a clock that was never set, and every
    /// interval computed from it reads as fifty years.
    ///
    /// All ones rather than nought, because nought is a real time -- the
    /// epoch itself -- and a field of them is a time the ground might
    /// believe.
    ///
    /// It is the largest value, so a time that cannot be told sorts after
    /// every time that can. That is the safe direction for the comparisons
    /// here: [`Timestamp::since`] refuses it outright, and a caller taking
    /// the later of two times gets the fault and so gets no answer, rather
    /// than quietly getting a real time and believing it.
    pub const CLOCK_FAULT: Self = Self { micros: u64::MAX };

    /// Create a new timestamp from the current system time
    pub fn now() -> Self {
        Self::at(SystemTime::now())
    }

    /// When a system clock reading happened, as a timestamp.
    ///
    /// For the times a program takes from its own clock rather than from
    /// telemetry -- a beacon's arrival, say -- so that they are shown by the
    /// one function that shows every other time here.
    ///
    /// A reading before the epoch, or one too far past it to count in
    /// microseconds, is [`Timestamp::CLOCK_FAULT`]. A clock set that wrongly
    /// is a fault in its own right, and saying so is better both than a
    /// panic in a program watching a spacecraft and than the epoch, which is
    /// a time the ground would take for a real one.
    ///
    /// # Arguments
    ///
    /// * `time` - The clock reading.
    ///
    /// # Returns
    ///
    /// The reading as a timestamp, or [`Timestamp::CLOCK_FAULT`].
    pub fn at(time: SystemTime) -> Self {
        let Ok(since) = time.duration_since(UNIX_EPOCH) else {
            return Self::CLOCK_FAULT;
        };
        match u64::try_from(since.as_micros()) {
            Ok(micros) if micros != Self::CLOCK_FAULT.micros => Self { micros },
            _ => Self::CLOCK_FAULT,
        }
    }

    /// This time in microseconds since the epoch, which is what it is.
    pub fn micros(&self) -> u64 {
        self.micros
    }

    /// Whether this is a clock that could not be read.
    ///
    /// Asked before a time is used for anything but showing it: see
    /// [`Timestamp::CLOCK_FAULT`].
    pub fn clock_failed(&self) -> bool {
        *self == Self::CLOCK_FAULT
    }

    /// How long after `earlier` this time is, or `None` if it is not after it.
    ///
    /// The one way an elapsed time is taken from two timestamps, so that no
    /// caller has to know the unit. `None` for a clock fault at either end as
    /// well as for this time being the earlier of the two: an interval
    /// measured against a clock that could not be read is a number with
    /// nothing behind it, and a time from the future is a clock that moved.
    /// Both are "cannot say", which is what every caller here does with the
    /// absence.
    ///
    /// # Arguments
    ///
    /// * `earlier` - The time to measure from.
    ///
    /// # Returns
    ///
    /// The time between them, or `None` for a clock fault at either end or an
    /// `earlier` that is later.
    pub fn since(&self, earlier: Timestamp) -> Option<Duration> {
        if self.clock_failed() || earlier.clock_failed() {
            return None;
        }
        self.micros
            .checked_sub(earlier.micros)
            .map(Duration::from_micros)
    }

    /// This time as it goes on the wire: eight bytes, most significant first.
    ///
    /// Most significant first because everything this software puts on the
    /// network is, unless the protocol it goes in says otherwise. It is the
    /// order of CCSDS and of the link's packets, so the eight bytes of time
    /// in a record a node makes -- the GPIO node's, for one -- are the eight
    /// bytes of time in an answer.
    ///
    /// Here rather than at each place that sends a time, so that the format
    /// is written down once and the test below is the whole of what holds it.
    ///
    /// # Returns
    ///
    /// The microseconds since the epoch, most significant byte first.
    pub fn to_be_bytes(&self) -> [u8; 8] {
        self.micros.to_be_bytes()
    }

    /// A time read off the wire, those eight bytes back again.
    ///
    /// All ones arrives as [`Timestamp::CLOCK_FAULT`] and is not rejected
    /// here: it is a value the spacecraft means to send, and what to do about
    /// it belongs to whatever was going to use the time.
    pub fn from_be_bytes(bytes: [u8; 8]) -> Self {
        Self {
            micros: u64::from_be_bytes(bytes),
        }
    }

    /// The time of day this names, as a panel shows it.
    ///
    /// UTC, and the date dropped: a panel has room for a time and wants it to
    /// be read at a glance, and every program here shows it the same way --
    /// tcs-moc's panels and tcs-sim's are read side by side while a link is
    /// being watched, so one of them showing local time would make a transfer
    /// look an hour old.
    ///
    /// A clock that could not be read shows [`NO_TRANSFER_TIME`], which is
    /// the shape every panel here already has for a time it cannot show.
    ///
    /// The fractions of a second are deliberately unused. A panel refreshed
    /// twice a second cannot show them, and a time that changed in its last
    /// digits between two looks would read as traffic that had not happened.
    ///
    /// # Returns
    ///
    /// The time as `hh:mm:ss` in UTC, or [`NO_TRANSFER_TIME`] for a clock
    /// fault.
    pub fn time_of_day(&self) -> String {
        let mut said = String::new();
        // Writing to a String cannot fail.
        let _ = self.write_time_of_day(&mut said);
        said
    }

    /// Writes the time of day as [`Timestamp::time_of_day`] says it, into
    /// text a caller keeps, so that a loop that says many allocates nothing
    /// once its text has room.
    ///
    /// # Arguments
    ///
    /// * `out` - Where it is written, after what is there.
    ///
    /// # Errors
    ///
    /// Whatever `out` refuses.
    pub fn write_time_of_day(
        &self,
        out: &mut impl std::fmt::Write,
    ) -> std::fmt::Result {
        if self.clock_failed() {
            return out.write_str(NO_TRANSFER_TIME);
        }
        let within_a_day = (self.micros / 1_000_000) % 86_400;
        write!(
            out,
            "{:02}:{:02}:{:02}",
            within_a_day / 3600,
            (within_a_day % 3600) / 60,
            within_a_day % 60
        )
    }
}

/// Data handler type
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum DHType {
    /// A handler whose device is at a network address.
    Network,
    /// A handler whose device is a device file, read as it comes.
    DeviceFile,
    /// A handler whose device is on a serial line.
    Serial,
    /// A handler whose device is a part on an I2C bus.
    I2c,
    /// A handler whose device is a SPI peripheral.
    Spi,
    /// A handler whose device is a temperature sensor on an I2C bus, fixed to
    /// a thermal mass: an `i2c` device that a simulated run may reach over UDP
    /// instead. See [`crate::node::device::i2c_tmass`].
    I2cTmass,
    /// And one that is a SPI peripheral: see
    /// [`crate::node::device::spi_tmass`].
    SpiTmass,
    /// A handler whose device is on a CAN bus.
    ///
    /// See [`crate::node::device::can`].
    Can,
    /// A handler whose device is a sensor's buffered samples.
    ///
    /// See [`crate::node::device::iio`].
    Iio,
    /// A handler whose device is an event device's absolute axes, read as a
    /// sample: a joystick.
    ///
    /// See [`crate::node::device::evdev`].
    Evdev,
    /// A handler whose device is a PTP hardware clock, read for its time
    /// and its offset from the system's.
    ///
    /// See [`crate::node::device::phc`].
    Phc,
    /// A handler whose device is a video capture device, read through
    /// V4L2 for its newest frame.
    ///
    /// See [`crate::node::device::v4l2`].
    V4l2,
    /// A handler whose device is a vendor-specific USB device, read and
    /// written through its own USB endpoints.
    ///
    /// See [`crate::node::device::usb`].
    Usb,
    /// A handler whose device is one value of a Bluetooth Low Energy
    /// sensor, reached through the attribute protocol.
    ///
    /// See [`crate::node::device::bluetooth`].
    Bluetooth,
    /// A handler whose device is software on another core, reached over an
    /// rpmsg channel.
    ///
    /// Experimental; see [`crate::node::device::rpmsg`].
    Rpmsg,
    /// A handler whose device is a set of discrete lines, watched.
    ///
    /// See [`crate::node::device::gpio`].
    GpioIn,
    /// The same, driven.
    GpioOut,
    /// The same, some watched and some driven.
    GpioInout,
    /// A handler whose device is on a synchronous serial line, which Linux
    /// drives as a network interface.
    ///
    /// Experimental; see [`crate::node::device::hdlc`].
    Hdlc,
}

// The rule about two nodes wanting one thing is `graph::check`'s. It was here
// as well, over the handlers a device section produced: a `Claim`, a
// `claims_of` and a `no_two_handlers_claim_one_thing`, which nothing called
// once the rule moved to the graph. One copy, in the one place a configuration
// is checked -- two would be two answers to the question of what a bus shares.
// `one_host` stays here, because two files naming one host differently is
// asked about outside that rule too.

/// The names that mean this host, as one name.
///
/// Only the names that are certainly this host. Two names for some other host
/// -- a hostname and the address it resolves to -- are left as written, since
/// resolving them is a question for the network and not for a file.
///
/// Public because two files naming one host differently is the same question as
/// two handlers doing so: a simulator configuration stating `localhost` for a
/// device the tcspecial configuration put at `127.0.0.1` has not disagreed
/// with it.
///
/// # Arguments
///
/// * `address` - A host, as a file writes it.
///
/// # Returns
///
/// `localhost` for any name of this host, and `address` as written for any
/// other.
pub fn one_host(address: &str) -> String {
    match address {
        "localhost" | "127.0.0.1" | "::1" => "localhost".to_string(),
        other => other.to_string(),
    }
}

/// Whether a datagram came from the socket a configuration names.
///
/// Every link in the `tcspecial` section is written down at both ends, which
/// is what makes this possible at all: a beacon, a command, a response and a
/// device's telemetry each have one place they are supposed to come from, and
/// anything else arriving at that socket is somebody else's traffic or
/// somebody's mistake. Acting on it would be acting on what the configuration
/// did not describe.
///
/// The port must match, unless the configuration names port 0: a ground that
/// cannot send from a port of its own choosing -- Yamcs sends each command
/// from whatever port the system gives it -- is named with port 0, and then
/// any port from that host is it. Off unless a file writes port 0, and only
/// a sender may be written so: see [`sender_of`]. The address must match too
/// -- `localhost`, `127.0.0.1` and `::1` counting as one host, as they do
/// everywhere else in these rules -- unless the configuration names every
/// interface, in which case the address a datagram carries is whichever
/// interface the route chose and there is nothing written down to compare it
/// with.
///
/// Asked of every datagram on those links, so it allocates nothing: the
/// address a datagram came from is written into a buffer on the stack and
/// compared as text, by the same rule [`one_host`] states.
///
/// # Arguments
///
/// * `stated` - The socket the configuration says the datagram comes from.
/// * `from`   - Where the datagram came from.
///
/// # Returns
///
/// Whether `from` is the socket `stated` names.
pub fn came_from(stated: &HostPort, from: &SocketAddr) -> bool {
    if stated.port != 0 && from.port() != stated.port {
        return false;
    }
    if binds_every_interface(&stated.address) {
        return true;
    }

    // The longest an IP address is written: an IPv6 address with an IPv4
    // tail, which is 45 characters.
    let mut text = [0u8; 46];
    let Some(len) = written(&from.ip(), &mut text) else {
        return false;
    };
    let from = std::str::from_utf8(&text[..len]).unwrap_or("");
    let this_host =
        |name: &str| matches!(name, "localhost" | "127.0.0.1" | "::1");
    if this_host(&stated.address) {
        this_host(from)
    } else {
        stated.address == from
    }
}

/// `value` written into `out`, as `Display` writes it: the bytes it took, or
/// `None` where it does not fit.
///
/// # Arguments
///
/// * `value` - What to write.
/// * `out`   - The buffer it is written into, from the start.
///
/// # Returns
///
/// How many bytes of `out` it took, or `None` if it does not fit.
fn written(value: &impl std::fmt::Display, out: &mut [u8]) -> Option<usize> {
    use std::fmt::Write;

    struct Into<'a> {
        out: &'a mut [u8],
        at: usize,
    }

    impl Write for Into<'_> {
        fn write_str(&mut self, said: &str) -> std::fmt::Result {
            let end = self.at + said.len();
            let room = self.out.get_mut(self.at..end).ok_or(std::fmt::Error)?;
            room.copy_from_slice(said.as_bytes());
            self.at = end;
            Ok(())
        }
    }

    let mut into = Into { out, at: 0 };
    write!(into, "{value}").ok()?;
    Some(into.at)
}

/// Whether an address binds every interface rather than one of them.
///
/// A wildcard claims a port on every address at once, which is why it has to
/// be told from a host: a handler at `localhost:4000` and a command link at
/// `0.0.0.0:4000` do collide, without naming one host between them.
///
/// # Arguments
///
/// * `address` - A host, as a file writes it.
///
/// # Returns
///
/// Whether it is empty, `0.0.0.0`, `::` or `*`.
pub(crate) fn binds_every_interface(address: &str) -> bool {
    address.is_empty()
        || address == "0.0.0.0"
        || address == "::"
        || address == "*"
}

impl DHType {
    /// Every kind, in the order [`DHType::spellings`] lists them: the
    /// interfaces a device node may be reached over, and the kinds a simulator
    /// file may simulate.
    pub const ALL: [DHType; 19] = [
        DHType::Network,
        DHType::DeviceFile,
        DHType::Serial,
        DHType::I2c,
        DHType::Spi,
        DHType::I2cTmass,
        DHType::SpiTmass,
        DHType::Can,
        DHType::Iio,
        DHType::Evdev,
        DHType::Phc,
        DHType::V4l2,
        DHType::Usb,
        DHType::Bluetooth,
        DHType::Rpmsg,
        DHType::GpioIn,
        DHType::GpioOut,
        DHType::GpioInout,
        DHType::Hdlc,
    ];

    /// The word a configuration file uses for this kind.
    ///
    /// One table, read in both directions and from both files, so that the
    /// tcspecial configuration and the simulator file cannot disagree about
    /// what a kind is called. The spellings are also what an error says, which
    /// is how a file is told what it could have written instead.
    ///
    /// # Returns
    ///
    /// The kind's word: `network`, `device-file`, `i2c` and so on.
    pub fn spelling(&self) -> &'static str {
        match self {
            DHType::Network => "network",
            DHType::DeviceFile => "device-file",
            DHType::Serial => "serial",
            DHType::I2c => "i2c",
            DHType::Spi => "spi",
            DHType::I2cTmass => "i2c_tmass",
            DHType::SpiTmass => "spi_tmass",
            DHType::Can => "can",
            DHType::Iio => "iio",
            DHType::Evdev => "evdev",
            DHType::Phc => "phc",
            DHType::V4l2 => "v4l2",
            DHType::Usb => "usb",
            DHType::Bluetooth => "bluetooth",
            DHType::Rpmsg => "rpmsg",
            DHType::GpioIn => "gpio_in",
            DHType::GpioOut => "gpio_out",
            DHType::GpioInout => "gpio_inout",
            DHType::Hdlc => "hdlc",
        }
    }

    /// Which kind a file's word names, if it names one.
    ///
    /// `device` was what a file in the filesystem used to be called, and is
    /// not a kind any more: "device" meant that and a piece of hardware on a
    /// bus at once, which is the one place the two had to be told apart. It
    /// is left out here rather than quietly accepted, so that a file still
    /// using it is told the name it has now -- see [`DHType::renamed`].
    pub fn from_spelling(text: &str) -> Option<DHType> {
        DHType::ALL.into_iter().find(|kind| kind.spelling() == text)
    }

    /// The kind this one is reached as: its own, but for a kind that is
    /// another kind's device under a name of its own -- an `i2c_tmass` is
    /// reached as an `i2c` device is, and a `spi_tmass` as a `spi`
    /// peripheral. See [`crate::node::device::i2c_tmass`].
    ///
    /// The one place that says so, so that locating, opening, judging and
    /// checking a node ask the same question and a rule written for `i2c` is
    /// the sensor's too.
    ///
    /// # Returns
    ///
    /// The kind whose rules this one is held to.
    pub fn reached_as(self) -> DHType {
        match self {
            DHType::I2cTmass => DHType::I2c,
            DHType::SpiTmass => DHType::Spi,
            other => other,
        }
    }

    /// Whether this kind is hardware: a piece of hardware, a particular part
    /// by a particular maker, which a configuration writes under its maker
    /// and part number (see [`crate::node::chip`]).
    ///
    /// Every kind but two. A `network` device is a socket at an address,
    /// the same to tcspecial whatever answers it, and a `device-file` one is
    /// a file; neither is a part. The one statement of which kinds are
    /// hardware, so that the readers, the writers and the checks cannot
    /// disagree about where a maker may be written.
    ///
    /// # Returns
    ///
    /// `true` for every kind but `network` and `device-file`.
    pub fn is_hardware(self) -> bool {
        !matches!(self, DHType::Network | DHType::DeviceFile)
    }

    /// "a" or "an", for a sentence naming this kind.
    ///
    /// `i2c` is the reason this exists: "a i2c device" is not a thing anyone
    /// writes, and these words appear in errors people read.
    ///
    /// # Returns
    ///
    /// "an" for `i2c`, `i2c_tmass`, `iio` and `evdev`, "a" for every other
    /// kind.
    pub fn article(&self) -> &'static str {
        match self {
            DHType::I2c | DHType::I2cTmass | DHType::Iio | DHType::Evdev => {
                "an"
            }
            _ => "a",
        }
    }

    /// Every kind, as a file would write them, for an error to list.
    pub fn spellings() -> String {
        "network, device-file, serial, i2c, spi, i2c_tmass, spi_tmass, can, \
         iio, evdev, phc, v4l2, usb, bluetooth, rpmsg, gpio, or hdlc"
            .to_string()
    }

    /// The name this word used to be, for a file that still writes it.
    ///
    /// A file written against the older spelling is told the name the thing
    /// has now rather than being told its word is not a kind, which is what
    /// `polling_interval_ms` is told about `packet_interval_ms`: the author of
    /// such a file wrote something that was right once, and the useful answer
    /// is the new word and not a list of nine.
    ///
    /// # Arguments
    ///
    /// * `text` - The word a file wrote for a kind.
    ///
    /// # Returns
    ///
    /// The kind's word now, if `text` is an older one; `None` if it is not.
    pub fn renamed(text: &str) -> Option<&'static str> {
        match text {
            "device" => Some("device-file"),
            _ => None,
        }
    }
}

/// The word a configuration file uses for a raw socket's transport.
pub const RAW: &str = "raw";

impl NetworkProtocol {
    /// The word a configuration file uses for this transport.
    ///
    /// # Returns
    ///
    /// The transport's word: `tcp`, `udp`, `unix_stream`, `unix_dgram` or
    /// `raw`.
    pub fn spelling(&self) -> &'static str {
        match self {
            NetworkProtocol::Tcp => "tcp",
            NetworkProtocol::Udp => "udp",
            NetworkProtocol::UnixStream => "unix_stream",
            NetworkProtocol::UnixDgram => "unix_dgram",
            NetworkProtocol::Raw(_) => RAW,
        }
    }

    /// Which transport a file's word names, if it names one.
    ///
    /// Not `raw`, which names a transport only with the `ip_protocol` beside
    /// it: see [`crate::graph::reach`], which reads the two together.
    ///
    /// # Arguments
    ///
    /// * `text` - The word a file wrote for a transport.
    ///
    /// # Returns
    ///
    /// The transport it names, or `None` if it names none, or is `raw`.
    pub fn from_spelling(text: &str) -> Option<NetworkProtocol> {
        [
            NetworkProtocol::Tcp,
            NetworkProtocol::Udp,
            NetworkProtocol::UnixStream,
            NetworkProtocol::UnixDgram,
        ]
        .into_iter()
        .find(|protocol| protocol.spelling() == text)
    }

    /// Every transport, as a file would write them, for an error to list.
    pub fn spellings() -> String {
        "tcp, udp, unix_stream, unix_dgram, or raw".to_string()
    }

    /// Whether this transport is a stream of bytes, with no packets of its
    /// own -- so that a node on it says where one of its packets ends, as a
    /// line does. A datagram is a packet already.
    pub fn is_stream(&self) -> bool {
        matches!(self, NetworkProtocol::Tcp | NetworkProtocol::UnixStream)
    }
}

/// Data handler name
///
/// What a handler is called and what it is addressed by: commands name a
/// handler with it, telemetry answers with it, and tcspecial keeps its
/// handlers in order of it. Ordered and hashed for that reason -- a name is a
/// map key -- and the configuration holds every name in a file to being
/// distinct, there being nothing else to tell two handlers apart.
#[derive(
    Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct DHName(pub String);

impl DHName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }
}

/// Which node of a configuration a command is about.
///
/// A node's position among the configuration's nodes sorted by name, counting
/// from nought: the node id
/// [`crate::graph::telemetry::ids`] gives, and not a number invented for
/// commands. The id in a command and the port that node's telemetry arrives
/// on are therefore the same number, worked out in one place.
///
/// A number and not a name, because every message carrying a name is a
/// message whose construction and parsing have a length to get right, where a
/// number is a field like the sequence and the type beside it. Four bytes,
/// most significant first, as the sequence number is.
///
/// What makes the two ends mean the same node by one id is the digest: it is
/// computed over the configuration including the order the nodes appear in,
/// so two ends whose digests agree have read the same nodes in the same
/// order. Agreeing about the digest is what CONNECT establishes, and a ground
/// station whose digest does not match the vehicle's does not send commands
/// about nodes at all.
#[derive(
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
)]
pub struct NodeId(pub u32);

impl NodeId {
    /// The id a node's position gives it.
    ///
    /// A position too large for the field saturates, which is a vehicle of
    /// four thousand million nodes and so is not a case anything will meet; it
    /// is written down rather than left to wrap, a wrapped id being a command
    /// about the wrong node.
    pub fn of(position: usize) -> Self {
        Self(u32::try_from(position).unwrap_or(u32::MAX))
    }

    /// This id as a position in the configuration's nodes.
    pub fn position(&self) -> usize {
        self.0 as usize
    }

    /// This id as it goes on the wire: four bytes, most significant first.
    ///
    /// The order a [`Timestamp`] goes in, for the reason given there.
    ///
    /// # Returns
    ///
    /// The id, most significant byte first.
    pub fn to_be_bytes(&self) -> [u8; 4] {
        self.0.to_be_bytes()
    }

    /// An id read off the wire.
    ///
    /// Any four bytes are a well-formed id, which is the point of a
    /// fixed-length field: an id the configuration does not have is a thing to
    /// answer rather than a thing that fails to parse.
    pub fn from_be_bytes(bytes: [u8; 4]) -> Self {
        Self(u32::from_be_bytes(bytes))
    }
}

impl std::fmt::Display for NodeId {
    /// The number, which is what a message carries. The ground shows the
    /// node's name, which it has from the configuration it read.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// Arm key for restart commands
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArmKey(pub u64);

/// What one node of a graph has moved.
///
/// Since the vehicle started, and not since the node was last enabled: a node
/// that was stopped and started again has moved what it moved before, and an
/// operator asking what a device has done wants the answer for the flight
/// rather than for the latest spell of it.
///
/// Not the same thing as what a pass reports. `Moved` says what one pass did,
/// which is how the loop reports itself; this says what this node has done
/// since the vehicle came up. A query answered from a pass's figures would
/// answer about the last twenty milliseconds.
///
/// Named for what a node does: a node has one interface and two directions --
/// what the vehicle takes from it and what the vehicle gives it -- so those
/// are the words.
#[derive(
    Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq,
)]
pub struct NodeCounts {
    /// Bytes the vehicle has taken from this node.
    pub taken_bytes: u64,
    /// Reads that produced them.
    ///
    /// A read of nought bytes is not counted: it is the ordinary answer from
    /// a device with nothing to say, and counting it would make a silent
    /// device the busiest thing in the telemetry.
    pub reads: u64,
    /// Reads that failed.
    pub reads_failed: u64,
    /// Bytes the vehicle has given this node.
    pub given_bytes: u64,
    /// Deliveries that carried them.
    pub writes: u64,
    /// Deliveries this node refused.
    pub writes_failed: u64,
    /// Deliveries dropped because the node was disabled.
    ///
    /// Apart from `writes_failed`, because they are different news: a refused
    /// delivery is a node that would not take what it was given, and a
    /// dropped one is the configuration working as the ground asked.
    pub dropped: u64,
    /// Triggers sent to a node that has to be asked.
    ///
    /// Counted on its own because nothing else counts it: a trigger is a
    /// write with no read behind it, so without this it would appear in no
    /// count at all, and a device that had stopped answering would look
    /// exactly like a vehicle that had stopped asking.
    pub asks: u64,
    /// Triggers the node would not take.
    ///
    /// Apart from `asks` because the two say different things: a device that
    /// is answering, one that has gone away, and a vehicle that has given up
    /// asking are three states, and one count of attempts could not tell them
    /// apart.
    pub asks_failed: u64,
    /// Datagrams turned away from this node's socket because they came from
    /// somewhere other than its device.
    ///
    /// A datagram socket that knows where its device is reads only what
    /// comes from there; anything else would be a reading nobody could tell
    /// from the device's own. Counted rather than named, so that a flood of
    /// them is one number climbing and not a log filling: a count that moves
    /// at all is something on the vehicle's network that should not be
    /// talking to this node.
    ///
    /// Defaulted where it is read, so that an answer from a vehicle built
    /// before it was counted still reads, as nought.
    #[serde(default)]
    pub strangers: u64,
    /// When this node last moved anything, either way.
    ///
    /// `None` for a node that has moved nothing, which is not the same as a
    /// node that moved something a long time ago: the first has never
    /// spoken, and the second has gone quiet.
    pub last_moved: Option<Timestamp>,
}
/// Bytes of one transfer kept for display.
///
/// A data handler's panel shows what it last sent and last received. Keeping
/// the whole of a packet to show eight bytes of it would cost a buffer per
/// direction per handler, so only the head is kept, and only this much of it.
pub const DH_SAMPLE_BYTES: usize = 8;

/// What a panel shows where a time would go before there is one.
///
/// A direction that has carried nothing has no time to show, and showing one
/// anyway -- the hour the window opened, or midnight -- would read as a
/// transfer that never happened. One constant, because tcs-moc's panels and
/// tcs-sim's are read side by side and have to say it the same way.
pub const NO_TRANSFER_TIME: &str = "--:--:--";

/// Bytes as a panel shows them: hex pairs, and an ellipsis if there were
/// more than `max_len` of them.
///
/// # Arguments
///
/// * `bytes`   - The bytes to show.
/// * `max_len` - The most of them to show.
///
/// # Returns
///
/// Up to `max_len` of the bytes as upper-case hex pairs separated by spaces,
/// with `...` after them if there were more.
pub fn bytes_to_hex(bytes: &[u8], max_len: usize) -> String {
    let shown = &bytes[..bytes.len().min(max_len)];
    let hex: Vec<String> = shown.iter().map(|b| format!("{:02X}", b)).collect();
    let mut result = hex.join(" ");

    if bytes.len() > max_len {
        result.push_str("...");
    }

    result
}

/// The time and the first few bytes of one transfer.
///
/// Fixed size and `Copy`, so that recording one costs no allocation on the
/// path that moves device data, and so that telemetry carrying one has a
/// layout that does not depend on what the device sent.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct DHSample {
    /// When the transfer happened, or `None` if none has.
    ///
    /// This is the time the data moved, not the time it was asked about: a
    /// panel showing the latter would count every query as activity.
    pub time: Option<Timestamp>,
    /// How many of `bytes` are data.
    pub len: u8,
    /// Bytes in the whole transfer, of which `bytes` holds the head.
    ///
    /// Kept so that a display can say a packet was longer than what is shown.
    /// Without it, a transfer of exactly [`DH_SAMPLE_BYTES`] and one of a
    /// thousand look identical.
    pub total: u32,
    /// The first [`DH_SAMPLE_BYTES`] bytes of the transfer, or fewer.
    pub bytes: [u8; DH_SAMPLE_BYTES],
}

impl Default for DHSample {
    fn default() -> Self {
        Self {
            time: None,
            len: 0,
            total: 0,
            bytes: [0; DH_SAMPLE_BYTES],
        }
    }
}

impl DHSample {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a transfer that has just happened.
    ///
    /// Longer data is truncated to what fits; the panel shows a head and says
    /// so, and the rest is of no use to it.
    ///
    /// # Arguments
    ///
    /// * `data` - What the transfer carried, of which the head is kept.
    pub fn record(&mut self, data: &[u8]) {
        let len = data.len().min(DH_SAMPLE_BYTES);
        // Cleared rather than overwritten in place, or a short transfer after
        // a long one would leave the tail of the long one behind it.
        self.bytes = [0; DH_SAMPLE_BYTES];
        self.bytes[..len].copy_from_slice(&data[..len]);
        self.len = len as u8;
        self.total = u32::try_from(data.len()).unwrap_or(u32::MAX);
        self.time = Some(Timestamp::now());
    }

    /// The bytes recorded, which is at most [`DH_SAMPLE_BYTES`] of them.
    pub fn data(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len).min(DH_SAMPLE_BYTES)]
    }

    /// Whether any transfer has been recorded.
    pub fn is_empty(&self) -> bool {
        self.time.is_none()
    }

    /// The two strings a panel shows for this sample: when, and what.
    ///
    /// Both programs' panels have a line of this shape, and they show the
    /// same transfer from opposite ends of it, so there is one description of
    /// how it reads. A sample with no time is a direction that has carried
    /// nothing, which is not the same as one that carried no bytes: it shows
    /// [`NO_TRANSFER_TIME`] and no data.
    ///
    /// The bytes, as bytes. What came from a node that sends values is better
    /// shown as the number it is: see [`DHSample::panel_lines_of`], which is
    /// what a panel with the configuration in hand calls.
    pub fn panel_lines(&self) -> (String, String) {
        self.panel_lines_of(None)
    }

    /// The same two strings, with the data read as a number in its unit
    /// where the node that sent it sends values.
    ///
    /// `unit` is the configuration's answer about that node -- see
    /// `crate::graph::units::unit_of` -- and not a guess from the data:
    /// every four bytes are a value, so a datum of four characters would
    /// otherwise be shown as a number.
    ///
    /// A reading shows as the shortest decimal that is the number, with the
    /// unit after it, because what a reader of a panel wants from this line
    /// is the reading. Hexadecimal was what every line showed, and for a
    /// reading it was eight characters of nothing anybody could act on.
    ///
    /// Anything that cannot be read as a value falls back to the bytes --
    /// including a sample of a value that was truncated, which cannot happen
    /// today, a value being shorter than a sample. A node that sends values
    /// and sent something else has something wrong with it, and the bytes are
    /// what says so; a number made out of the wrong four bytes would hide it.
    ///
    /// # Arguments
    ///
    /// * `unit` - What the node that sent the data sends values in, or
    ///            `None` where it does not send values.
    ///
    /// # Returns
    ///
    /// The time of day of the transfer, and its data as a number with its
    /// unit or as hex; [`NO_TRANSFER_TIME`] and nothing for a sample with no
    /// time.
    pub fn panel_lines_of(
        &self,
        unit: Option<crate::unit::Unit>,
    ) -> (String, String) {
        let Some(time) = self.time else {
            return (NO_TRANSFER_TIME.to_string(), String::new());
        };

        if let (Some(unit), false) = (unit, self.was_truncated()) {
            if let Ok(number) = crate::node::vehicle::compute::from_value(
                self.data(),
                unit,
                "what arrived",
            ) {
                let shown = crate::node::vehicle::compute::as_text(number);
                return (time.time_of_day(), format!("{shown} {unit}"));
            }
        }

        // The sample truncated the transfer when it was recorded, so
        // bytes_to_hex is never the one doing it here; the ellipsis comes
        // from how much of the whole the sample kept.
        let mut data = bytes_to_hex(self.data(), DH_SAMPLE_BYTES);
        if self.was_truncated() {
            data.push_str("...");
        }
        (time.time_of_day(), data)
    }

    /// Whether the transfer was longer than the bytes kept from it.
    pub fn was_truncated(&self) -> bool {
        self.total as usize > self.data().len()
    }
}

/// Network protocol type
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum NetworkProtocol {
    Tcp,
    Udp,
    UnixStream,
    UnixDgram,
    /// IP datagrams of one protocol number, carried on a raw socket:
    /// `SOCK_RAW` with the number the device's `ip_protocol` states, from
    /// IANA's list of protocol numbers. The device's own bytes are what the
    /// datagram carries; the IP header is the kernel's, on the way out and on
    /// the way in.
    Raw(IpProtocol),
}

/// An IP protocol number a raw socket may be opened with: 1 to 254.
///
/// Not 0, which on a raw socket is no protocol at all -- `IPPROTO_IP` is a
/// level for socket options, and a raw socket opened with it is refused by
/// the kernel -- and not 255, `IPPROTO_RAW`, which can only send: a device
/// that could never be read would be a device nobody could tell was there.
#[derive(
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
)]
pub struct IpProtocol(u8);

impl IpProtocol {
    /// The number, if a raw socket may be opened with it.
    pub fn of(number: u8) -> Option<IpProtocol> {
        (1..=254).contains(&number).then_some(IpProtocol(number))
    }

    /// The number the socket is opened with.
    pub fn number(&self) -> u8 {
        self.0
    }
}

impl std::fmt::Display for IpProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The two ends of the beacon link.
///
/// Both ends resolve this the same way, out of the same two files, which is
/// why it is one value: tcspecial makes its sending socket out of `send` and
/// sends to `recv`, a ground station makes its receiving socket out of `recv`
/// and accepts beacons from `send` and nowhere else, and a pair that
/// disagreed would lose every beacon with nothing to show for it.
///
/// Here rather than in either program because both of them need it and
/// neither owns it. It was in tcspecial, which made a ground library wanting
/// the same two addresses either depend on the flight software or declare a
/// second type for the same pair -- and two types for one pair is how the two
/// ends come to disagree about where the link is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeaconLink {
    /// Where beacons originate: the address and port tcspecial binds the
    /// socket it sends them on to.
    pub send: HostPort,
    /// Where they are received: the address and port a ground station binds
    /// the socket it receives them on to.
    pub recv: HostPort,
}

impl BeaconLink {
    /// The beacon link a command interpreter's configuration states.
    ///
    /// What a configuration with no device set's `tcspecial` section to
    /// prefer comes to; see `tcspecial::config::beacon` for the pair of
    /// files.
    ///
    /// # Arguments
    ///
    /// * `ci` - The command interpreter's configuration.
    ///
    /// # Returns
    ///
    /// Its `beacon_send` and `beacon_recv`, as the two ends of the link, or
    /// `None` for one that answers over a software bus, whose beacon has no
    /// socket.
    pub fn of(ci: &CIConfig) -> Option<BeaconLink> {
        ci.sockets().map(|sockets| BeaconLink {
            send: sockets.beacon_send.clone(),
            recv: sockets.beacon_recv.clone(),
        })
    }
}

/// Configuration for a network endpoint
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetworkConfig {
    pub protocol: NetworkProtocol,
    pub address: String,
    pub port: u16,
}

/// Where a datagram device that speaks first sends from, where its node
/// says: its `sends_from`.
///
/// A device that speaks first is learnt from what arrives, so without this
/// the vehicle reads the first sender it hears as the device, whoever that
/// is. With it, the vehicle reads that address and nothing else, as it reads
/// a device it reaches at a stated address.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SendsFrom {
    /// A UDP device's host and port.
    Socket(tcsos::net::SocketAddr),
    /// A Unix datagram device's path.
    Path(String),
}

/// Configuration for a device endpoint
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceFileConfig {
    pub path: String,
}

/// Configuration for a serial endpoint
///
/// A device node and the framing of the line it opens. The framing is here
/// rather than left to whatever the port was last set to because a serial
/// line carries no negotiation: both ends must be told the same thing, and a
/// line read at the wrong rate delivers bytes that are wrong rather than
/// absent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SerialConfig {
    pub path: String,
    /// Line rate in bits per second.
    pub datarate: u32,
    /// Stop bits following each byte, which is what start-stop framing uses
    /// in place of a clock.
    pub stop_bits: StopBits,
    /// Parity per character, which is what termios sets.
    pub parity: Parity,
    /// Data bits per byte. A count rather than a `ByteLength`, which is the
    /// configuration language's checked form: by the time a handler is
    /// started the count has been checked, and this is the number the line
    /// is set to.
    pub byte_length: u8,
    /// The half-duplex turnaround of an RS-485 bus, and `None` for a line
    /// that is not one.
    ///
    /// Applied rather than recorded, unlike the synchronous terms above: the
    /// kernel takes it through an ioctl on the same device file, which is the
    /// file a handler has open. Experimental; see
    /// [`crate::node::device::serial::rs485`].
    #[serde(default)]
    pub rs485: Option<crate::Rs485Params>,
}

/// Configuration for an endpoint on an I2C bus
///
/// The one kind of endpoint that two of its own cannot be told apart by
/// name: several devices sit on one bus, so the bus device and the address
/// the master sends to are both needed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct I2cConfig {
    /// The bus device, such as `/dev/i2c-1`.
    pub bus: String,
    /// Address of the device on that bus.
    pub address: u16,
    /// Address with ten address bits rather than seven.
    pub ten_bit: bool,
    /// Append an SMBus packet error check to each transfer.
    pub pec: bool,
    /// The registers written, in order, each time the device is opened:
    /// its `setup`. Empty for a device that is not register-mapped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup: Vec<RegisterWrite>,
    /// The registers read, in order, for each reading: its `reads`. Empty
    /// for a stream device, which is read as a stream of bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<RegisterRead>,
}

impl I2cConfig {
    /// Whether the device is read register by register, rather than as a
    /// stream: whether it gives `reads`.
    ///
    /// # Returns
    ///
    /// `true` for a register-mapped device.
    pub fn register_mapped(&self) -> bool {
        !self.reads.is_empty()
    }

    /// How many bytes one reading of a register-mapped device is: its reads'
    /// sizes added up.
    ///
    /// # Returns
    ///
    /// The bytes, nought for a stream device.
    pub fn reading_bytes(&self) -> usize {
        self.reads.iter().map(|read| usize::from(read.bytes)).sum()
    }
}

/// A register read from an I2C device: an entry of its `reads`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegisterRead {
    /// The register's number, its pointer.
    pub register: u8,
    /// How many bytes it is: 1 to 32.
    pub bytes: u8,
}

/// A register written to an I2C device: an entry of its `setup`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegisterWrite {
    /// The register's number, its pointer.
    pub register: u8,
    /// Its value, in the order the chip takes its bytes on the wire: the
    /// value's most significant byte first, as it is written.
    pub value: Vec<u8>,
}

/// Configuration for a SPI endpoint
///
/// A device node, which names the bus and the chip select together, and the
/// terms the peripheral is clocked on. Like a serial line and unlike a
/// network address, none of it is negotiated.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpiConfig {
    pub path: String,
    /// Greatest clock rate the peripheral accepts, in Hz.
    pub max_speed: u32,
    pub mode: SpiMode,
    /// Bits per word, as a count: see `SerialConfig::byte_length`.
    pub bits_per_word: u8,
    pub bit_order: BitOrder,
    pub cs_active: CsActive,
}

/// Configuration for an endpoint that is a set of discrete lines
///
/// See [`crate::node::device::gpio`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GpioConfig {
    /// Which of the three types it is.
    pub kind: crate::node::device::gpio::Kind,
    /// The chip's character device: `/dev/gpiochip0`.
    pub path: String,
    /// The offsets of the lines watched, lowest first: see
    /// [`crate::node::device::gpio::lines_of`]. None but for a `gpio_in`.
    pub inputs: Vec<u32>,
    /// And of the lines driven. None for a `gpio_in`.
    pub outputs: Vec<u32>,
    /// What holds a line nothing is driving.
    pub bias: crate::Bias,
    /// How long a line must be steady before a change counts, where the file
    /// asks for it.
    pub debounce: Option<Duration>,
    /// How often what the lines are is reported -- what a `gpio_in`'s are,
    /// and what a `gpio_inout`'s were last told -- as one whole number with a
    /// bit per line: required of both, and `None` for a `gpio_out`.
    pub state_interval: Option<Duration>,
    /// Where tcs-sim answers for the lines over UDP, in a run that simulates
    /// them; `None` where the chip is opened, which is always under the
    /// flight setting. Set by [`crate::graph::reach::Reach::opened`] and never
    /// read from a file, so a node's lines are the same whichever it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim_address: Option<tcsos::net::SocketAddr>,
}

impl GpioConfig {
    /// Every line of the request, watched and driven, lowest first: the
    /// order the kernel is asked for them in, and so the order it counts
    /// them by.
    ///
    /// # Returns
    ///
    /// The offsets.
    pub fn lines(&self) -> Vec<u32> {
        let mut lines: Vec<u32> =
            self.inputs.iter().chain(&self.outputs).copied().collect();
        lines.sort_unstable();
        lines
    }
}

/// Configuration for an endpoint that is an rpmsg channel
///
/// Experimental; see [`crate::node::device::rpmsg`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RpmsgConfig {
    /// The character device the channel is: `/dev/rpmsg0`.
    pub path: String,
    /// The service name the remote announced it with, which is what
    /// identifies the channel: a node's number is assigned as channels
    /// appear.
    pub service: String,
    /// The greatest number of bytes one message carries, where the platform
    /// is not the usual one; see
    /// [`crate::node::device::rpmsg::USUAL_MESSAGE_BYTES`].
    pub max_message_bytes: Option<u32>,
}

/// Configuration for an endpoint that is a sensor's sample buffer
///
/// See [`crate::node::device::iio`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IioConfig {
    /// The character device the buffer is read from: `/dev/iio:device0`.
    ///
    /// All there is. Which channels are enabled and how fast the device
    /// samples are set through `sysfs` by whoever brought the sensor up, so a
    /// device says neither: see [`crate::node::device::iio`].
    pub path: String,
}

/// Configuration for an endpoint that is an event device's absolute axes
///
/// See [`crate::node::device::evdev`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EvdevConfig {
    /// The event device: `/dev/input/eventN`, or better a stable name under
    /// `/dev/input/by-id/`, since the numbers of `eventN` follow the order
    /// devices are found in.
    pub path: String,
    /// The axes each reading reports, in order, each with the range the
    /// device must state for it. Empty until the node's `axes` are read
    /// onto it, which `crate::graph::reach` does and requires.
    pub axes: Vec<crate::node::device::evdev::Axis>,
}

/// Configuration for an endpoint that is a PTP hardware clock
///
/// See [`crate::node::device::phc`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhcConfig {
    /// The clock: `/dev/ptpN`, or better a stable name a udev rule gives
    /// it, such as linuxptp's `/dev/ptp_<interface>`, since the numbers of
    /// `ptpN` follow the order clocks are found in.
    pub path: String,
}

/// Configuration for an endpoint that is a video capture device, read
/// through V4L2
///
/// See [`crate::node::device::v4l2`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct V4l2Config {
    /// The device: `/dev/videoN`, or better a stable name under
    /// `/dev/v4l/by-id` or `/dev/v4l/by-path`, since the numbers of
    /// `videoN` follow the order devices are found in.
    pub path: String,
    /// The frame's width, in pixels.
    pub width: u32,
    /// The frame's height, in pixels.
    pub height: u32,
    /// The pixel format: V4L2's four-character code, such as `GREY`.
    pub pixel_format: String,
    /// How many buffers the device streams into.
    pub buffers: u32,
}

/// Configuration for an endpoint that is a vendor-specific USB device,
/// reached through usbfs
///
/// Found by its IDs rather than by a path, since the bus and device numbers
/// usbfs names it by change each time it is plugged in. See
/// [`crate::node::device::usb`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UsbConfig {
    /// The vendor ID, `idVendor`.
    pub vendor: u16,
    /// The product ID, `idProduct`.
    pub product: u16,
    /// The serial number, which tells apart two devices of one kind.
    pub serial: Option<String>,
    /// The USB endpoint its readings are read from: an IN endpoint's
    /// address, `0x81` to `0x8f`.
    pub in_endpoint: Option<u8>,
    /// The USB endpoint what reaches its moc-in is sent to: an OUT
    /// endpoint's address, `0x01` to `0x0f`.
    pub out_endpoint: Option<u8>,
    /// How many bytes one IN transfer asks for: the node's `read_size`,
    /// nought where there is no IN endpoint. Asked for exactly, because a
    /// transfer ends when it is full or the device sends a short packet,
    /// and a device whose readings fill whole packets sends none.
    pub in_transfer: u32,
}

/// Configuration for an endpoint that is one value of a Bluetooth Low
/// Energy sensor
///
/// Found by the adapter it is reached through, its device address and
/// that address's type, and within it by its service's and its own UUIDs.
/// See [`crate::node::device::bluetooth`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BluetoothConfig {
    /// The adapter, as the kernel names it: `hci0`.
    pub adapter: String,
    /// The sensor's device address, most significant byte first.
    pub address: [u8; 6],
    /// Whether the address is a random one, rather than public.
    pub random: bool,
    /// The service's UUID, most significant byte first.
    pub service: [u8; 16],
    /// The characteristic's UUID, most significant byte first.
    pub characteristic: [u8; 16],
    /// Whether its value is taken as the sensor notifies it, rather than
    /// read.
    pub notify: bool,
    /// What is done where a UUID names more than one.
    pub duplicates: crate::node::device::bluetooth::Duplicates,
    /// Whether the node reads the value: it has a line out and does not
    /// take notifications. Said by tcspecial as it opens the node, from its
    /// links, so that a characteristic that cannot be read is refused then;
    /// false until then.
    pub read: bool,
    /// Whether the node writes the value: it has a line in, a trigger or an
    /// init. Said as `read` is.
    pub write: bool,
}

/// Configuration for an endpoint on a CAN bus
///
/// See [`crate::node::device::can`] for what each term means
/// and which of them are applied.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CanConfig {
    /// The network interface the controller is: `can0`, or `vcan0` for the
    /// kernel's virtual bus.
    pub interface: String,
    /// The identifier this device's frames carry, which the handler filters
    /// on and sends its triggers with.
    pub can_id: u32,
    /// Whether frames are CAN FD, which is also what lets a packet be longer
    /// than eight bytes.
    pub fd: bool,
    /// Whether the controller loops frames back to other sockets on this host,
    /// which is what lets tcs-sim simulate the device.
    pub loopback: bool,
}

/// Configuration for an endpoint that is a synchronous serial line
///
/// An interface rather than a path: the kernel drives such a line as a network
/// interface, and the terms of the line are set with an ioctl on it rather
/// than with termios on a file descriptor. Experimental; see
/// [`crate::node::device::hdlc`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HdlcConfig {
    /// The network interface the card presents: `hdlc0`.
    pub interface: String,
    /// Which electrical standard the port is wired as.
    pub standard: crate::node::device::hdlc::Standard,
    /// Whose clock the bits are on.
    pub clock_type: ClockType,
    /// The clock rate in bits per second where this end generates the clock,
    /// and `None` where the far end does.
    pub clock_rate: Option<u32>,
    /// Whether the port is put in loopback.
    pub loopback: bool,
    /// How the bits are carried on the wire.
    pub encoding: Encoding,
    /// What checks a frame: the kernel's own `parity` for raw HDLC.
    pub frame_check: FrameCheck,
}

/// What a data handler does its device I/O on, and so what kind it is.
///
/// One variant per kind of endpoint, each carrying what that kind needs to be
/// opened and operated. A kind is not a protocol: `Network` carries the
/// protocol it runs over, and the other four are not addressed that way at
/// all.
///
/// `DeviceFile` is a device file opened and read as it comes, and nothing
/// more: the kinds that are also device files but have terms of their own --
/// a serial line's framing, a bus address, a clock mode -- are their own
/// variants, because a handler that lost those on the way to being started
/// would open the right file and talk to it wrongly.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum EndpointConfig {
    Network(NetworkConfig),
    DeviceFile(DeviceFileConfig),
    Serial(SerialConfig),
    I2c(I2cConfig),
    Spi(SpiConfig),
    /// A temperature sensor on an I2C bus, reached as an `i2c` device is:
    /// the same configuration, a kind of its own. See [`DHType::I2cTmass`].
    I2cTmass(I2cConfig),
    /// And one that is a SPI peripheral. See [`DHType::SpiTmass`].
    SpiTmass(SpiConfig),
    /// See [`CanConfig`].
    Can(CanConfig),
    /// See [`IioConfig`].
    Iio(IioConfig),
    /// See [`EvdevConfig`].
    Evdev(EvdevConfig),
    /// See [`PhcConfig`].
    Phc(PhcConfig),
    /// See [`V4l2Config`].
    V4l2(V4l2Config),
    /// See [`UsbConfig`].
    Usb(UsbConfig),
    /// See [`BluetoothConfig`].
    Bluetooth(BluetoothConfig),
    /// Experimental; see [`RpmsgConfig`].
    Rpmsg(RpmsgConfig),
    /// See [`GpioConfig`].
    Gpio(GpioConfig),
    /// Experimental; see [`HdlcConfig`].
    Hdlc(HdlcConfig),
}

impl EndpointConfig {
    /// This endpoint, as the endpoint of `kind`: an `i2c` device's as an
    /// `i2c_tmass` sensor's, where `kind` is reached as its kind is. See
    /// [`DHType::reached_as`].
    ///
    /// # Arguments
    ///
    /// * `kind` - The kind the node is.
    ///
    /// # Returns
    ///
    /// The endpoint, of that kind where it is reached as this one is, and
    /// as it was otherwise.
    pub fn as_kind(self, kind: DHType) -> EndpointConfig {
        match (kind, self) {
            (DHType::I2cTmass, EndpointConfig::I2c(at)) => {
                EndpointConfig::I2cTmass(at)
            }
            (DHType::SpiTmass, EndpointConfig::Spi(at)) => {
                EndpointConfig::SpiTmass(at)
            }
            (_, endpoint) => endpoint,
        }
    }

    /// Which kind of data handler this endpoint makes.
    ///
    /// The one mapping from an endpoint to a kind, so that the ground asking
    /// for a handler and the spacecraft checking what was asked for cannot
    /// read the same configuration differently. START_DH carries the kind,
    /// and tcspecial refuses one that is not this.
    ///
    /// # Returns
    ///
    /// The kind, one for each variant of the endpoint.
    pub fn kind(&self) -> DHType {
        match self {
            EndpointConfig::Network(_) => DHType::Network,
            EndpointConfig::DeviceFile(_) => DHType::DeviceFile,
            EndpointConfig::Serial(_) => DHType::Serial,
            EndpointConfig::I2c(_) => DHType::I2c,
            EndpointConfig::Spi(_) => DHType::Spi,
            EndpointConfig::I2cTmass(_) => DHType::I2cTmass,
            EndpointConfig::SpiTmass(_) => DHType::SpiTmass,
            EndpointConfig::Can(_) => DHType::Can,
            EndpointConfig::Iio(_) => DHType::Iio,
            EndpointConfig::Evdev(_) => DHType::Evdev,
            EndpointConfig::Phc(_) => DHType::Phc,
            EndpointConfig::V4l2(_) => DHType::V4l2,
            EndpointConfig::Usb(_) => DHType::Usb,
            EndpointConfig::Bluetooth(_) => DHType::Bluetooth,
            EndpointConfig::Rpmsg(_) => DHType::Rpmsg,
            EndpointConfig::Gpio(gpio) => match gpio.kind {
                crate::node::device::gpio::Kind::In => DHType::GpioIn,
                crate::node::device::gpio::Kind::Out => DHType::GpioOut,
                crate::node::device::gpio::Kind::Inout => DHType::GpioInout,
            },
            EndpointConfig::Hdlc(_) => DHType::Hdlc,
        }
    }
}

/// How a device is made to send: on its own, or when asked.
///
/// Devices are generally one of two kinds, and which one a device is decides
/// where the timing of it is written down. A device that sends on its own
/// needs nothing from tcspecial, and how fast it sends is a property of the
/// device rather than of the handler -- so a tcspecial configuration says
/// nothing about it, and a simulated one takes its rate from the simulator
/// file. A device that answers a request needs tcspecial to send one, at some
/// rate, and both are flight behaviour: what to send comes from the device's
/// interface document and so belongs in the tcspecial configuration.
///
/// The two are exclusive by construction here: a periodic handler cannot be
/// given a trigger, because the variant has nowhere to put one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DHMode {
    /// The device sends on its own. Tcspecial reads what arrives.
    Periodic,
    /// The device answers a request, which tcspecial sends at an interval.
    Triggered {
        /// What to send, as bytes: a trigger is what a device's interface
        /// document asks for, which is as likely to be `0x55AA` as `READ\r`.
        /// A file may write it either way; see [`crate::trigger`].
        trigger: Vec<u8>,
        /// How often to send it. The tcspecial configuration's
        /// `packet_interval`: tcspecial does the sending, so the rate is
        /// flight behaviour.
        ///
        /// A `Duration` and not a count, because what is done with it is to
        /// wait: the file says a length of time and the code that sleeps,
        /// schedules and compares wants one too, so nothing in between has to
        /// remember which unit a number was in.
        interval: Duration,
    },
}

impl Default for DHMode {
    /// Periodic, which is both the commoner kind and what every tcspecial
    /// configuration written before there was a mode describes.
    fn default() -> Self {
        DHMode::Periodic
    }
}

impl DHMode {
    /// What to send and how often, for a handler that has to ask.
    ///
    /// # Returns
    ///
    /// The trigger and the interval it is sent at, or `None` for a periodic
    /// handler.
    pub fn polling(&self) -> Option<(&[u8], Duration)> {
        match self {
            DHMode::Periodic => None,
            DHMode::Triggered { trigger, interval } => {
                Some((trigger, *interval))
            }
        }
    }
}

/// Data handler configuration
///
/// Compared as a value so that one file's handlers can be held against
/// another's: a device set written in YAML and in XML must produce the same
/// handlers, and that is a comparison rather than an inspection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DHConfig {
    pub name: DHName,
    pub endpoint: EndpointConfig,
    pub packet_size: usize,
    /// Where this handler exchanges device data with the OC.
    ///
    /// Always UDP: that is the link between the OC and a data handler. Each
    /// handler has its own address, because the OC addresses a handler rather
    /// than the spacecraft and then the handler within it.
    ///
    /// `None` for a configuration that assigns none. A handler cannot be
    /// started without one -- it would have nowhere to send what it reads --
    /// but a file describing devices is complete without it.
    pub oc: Option<NetworkConfig>,
    /// The *ground's* end of this device's data link.
    ///
    /// The MOC binds this and says hello to [`DHConfig::oc`]; tcspecial binds
    /// that and answers where the hello came from. Two ends, two bases, one
    /// arithmetic rule -- `device_telemetry.dest_base` counted on by the
    /// device's own id --
    /// so both ends compute the same pair of ports from the same file and
    /// neither has to be told the other's.
    ///
    /// `None` for a set with no `tcspecial` section, as `oc` is: there is
    /// nothing for either end to bind.
    pub ground: Option<NetworkConfig>,
    /// How this device is made to send; see [`DHMode`].
    ///
    /// Defaulted rather than required, so that a tcspecial configuration
    /// written before there was a mode describes what it always described: a
    /// device that sends on its own.
    #[serde(default)]
    pub mode: DHMode,
    /// How long the ground waits for this device's data before calling it
    /// stale, in milliseconds.
    ///
    /// Read by the ground and by nothing aboard: an enabled device that has
    /// sent nothing for this long is a device whose panel says so. It is a
    /// property of the device rather than of the display -- how often a
    /// particular instrument has something to say is what decides it, and the
    /// same figure is right for whoever is watching.
    ///
    /// `None` for a device that does not say. The ground then has nothing to
    /// judge by and says that rather than guessing: a figure nobody chose
    /// would make a quiet device look late, or a late one look well.
    ///
    /// **Needs examination.** It is the one attribute here that only the
    /// ground reads, which is a shape this schema has not had before, and
    /// what a sensible interval is for a device that answers requests -- its
    /// data arriving only when tcspecial asks -- has not been worked through.
    #[serde(default)]
    pub stale_interval: Option<Duration>,
    /// Where this device sends from, where its node says: see [`SendsFrom`].
    ///
    /// Read by the simulator, whose simulated device sends from there; aboard
    /// it is [`crate::graph::reach::Reach::sends_from`] that is read.
    #[serde(default)]
    pub sends_from: Option<SendsFrom>,
    /// Where this device is reached over UDP when it is simulated, where its
    /// node says: see [`crate::graph::reach::Reach::sim_address`].
    ///
    /// Read by the simulator, whose simulated device is then a UDP socket there
    /// rather than anything at [`DHConfig::endpoint`], which is still what the
    /// device is and what its simulator entry is held to.
    #[serde(default)]
    pub sim_address: Option<tcsos::net::SocketAddr>,
    /// Whether the device is only driven: written to by the vehicle and
    /// never read, as a heater or a valve is.
    ///
    /// A simulated one sends nothing and watches what arrives, counting it, so
    /// that tcs-sim shows a driven device as it shows every other. Its
    /// simulator entry then needs no packet interval, there being nothing to
    /// send.
    #[serde(default)]
    pub driven: bool,
    /// The maker and part this device's node is written under, for one
    /// that is hardware: see [`crate::graph::PartOf`]. Not part of what is
    /// sent or stored, but what the simulator file's entry for the device is
    /// held to: the two files say what one device is, and must agree.
    #[serde(skip)]
    pub part: Option<crate::graph::PartOf>,
    /// Whether the device is a sensor, an actuator or both, as windows
    /// call it: see [`crate::graph::role`]. Not sent or stored; `None`
    /// where the handler was not made from a graph.
    #[serde(skip)]
    pub role: Option<crate::graph::role::Role>,
}

/// What the rules for `kind` make of these terms.
///
/// A node states them as its attributes, and [`crate::graph::reach`] gathers
/// them and asks here: the rules themselves are asked in one place, so that
/// no reader of a configuration can come to read them differently.
///
/// # Arguments
///
/// * `name` - The node's name, for the message.
/// * `kind` - The node's interface type.
/// * `wire` - The terms the node states.
///
/// # Returns
///
/// What the rules for `kind` settle.
///
/// # Errors
///
/// The rules' refusal, or a message if `kind` is a network or device file,
/// which has no link terms.
pub(crate) fn kind_of_terms(
    name: &str,
    kind: DHType,
    wire: crate::endpoint_config::LinkTerms,
) -> Result<crate::endpoint_config::GroupKind, String> {
    match kind {
        DHType::Serial => {
            crate::node::device::serial::group_kind_of(name, wire)
        }
        DHType::I2c => crate::node::device::i2c::group_kind_of(name, wire),
        DHType::Spi => crate::node::device::spi::group_kind_of(name, wire),
        DHType::I2cTmass => {
            crate::node::device::i2c_tmass::group_kind_of(name, wire)
        }
        DHType::SpiTmass => {
            crate::node::device::spi_tmass::group_kind_of(name, wire)
        }
        DHType::Can => crate::node::device::can::group_kind_of(name, wire),
        DHType::Iio => crate::node::device::iio::group_kind_of(name, wire),
        DHType::Evdev => crate::node::device::evdev::group_kind_of(name, wire),
        DHType::Phc => crate::node::device::phc::group_kind_of(name, wire),
        DHType::V4l2 => crate::node::device::v4l2::group_kind_of(name, wire),
        DHType::Usb => crate::node::device::usb::group_kind_of(name, wire),
        DHType::Bluetooth => {
            crate::node::device::bluetooth::group_kind_of(name, wire)
        }
        DHType::Rpmsg => crate::node::device::rpmsg::group_kind_of(name, wire),
        DHType::GpioIn | DHType::GpioOut | DHType::GpioInout => {
            let kind = crate::node::device::gpio::Kind::of(kind.spelling())
                .expect("a GPIO kind's spelling is a GPIO type");
            crate::node::device::gpio::group_kind_of(name, kind, wire)
        }
        DHType::Hdlc => crate::node::device::hdlc::group_kind_of(name, wire),
        other => {
            return Err(format!(
                "{} is not a kind of link this describes",
                other.spelling()
            ))
        }
    }
    .map_err(|e| format!("{e}"))
}

/// Payload bytes per telemetry log segment file, for a configuration that
/// does not say. The segment file header is added on top of this.
///
/// A size rather than a required value because it is a tuning choice with a
/// defensible answer, where the beacon attributes beside it are mission facts
/// with none: 64KiB is small enough that a lost segment loses little and large
/// enough that the per-file overhead is nothing.
pub fn default_log_segment_bytes() -> u32 {
    65_536
}

/// A host and a port, as one attribute writes them.
///
/// Four of the tcspecial section's attributes are one of these: where tcspecial
/// takes commands, where the MOC takes them, and the two bases the per-device
/// data links are counted from. One attribute apiece rather than two, as a
/// beacon address is: an address and a port only ever used together are one
/// fact about a configuration, and writing them apart invites a file that
/// states one and not the other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostPort {
    /// The host, as the file spelled it.
    ///
    /// Kept as text and not resolved when the file is read: what a name
    /// resolves to is the business of the moment the socket is made. It may be
    /// `0.0.0.0`, which is every interface, or one interface's own address, or
    /// a name.
    pub address: String,
    pub port: u16,
}

impl HostPort {
    /// This base, counted on by a device's own id.
    ///
    /// The one place the sum is taken, so that both ends of a link compute the
    /// same port from the same file: a device's data link is the base port
    /// plus the device's id, and the id is the position the device's name
    /// has among the configuration's -- see [`crate::graph::telemetry::ids`].
    ///
    /// Refused rather than wrapped where the sum leaves the range a port has:
    /// a configuration of three hundred devices based at 65400 describes
    /// something no socket can be, and the useful moment to say so is while
    /// somebody is reading the file.
    ///
    /// # Arguments
    ///
    /// * `id` - The device's id: its position in the configuration.
    ///
    /// # Returns
    ///
    /// A UDP endpoint at this base's host, at its port plus `id`.
    ///
    /// # Errors
    ///
    /// A message if the sum is more than 65535.
    pub fn at(&self, id: usize) -> Result<NetworkConfig, String> {
        let port = (self.port as usize).checked_add(id).ok_or_else(|| {
            format!("{}:{} plus {id} is not a port", self.address, self.port)
        })?;
        if port > u16::MAX as usize {
            return Err(format!(
                "{}:{} plus {id} is port {port}, and a port is at most 65535: \
                 a base this high leaves no room for the devices counted from \
                 it",
                self.address, self.port
            ));
        }
        Ok(NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: self.address.clone(),
            port: port as u16,
        })
    }
}

impl std::fmt::Display for HostPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.address, self.port)
    }
}

/// A host and a port, as `address:port`, or what is wrong with how it was
/// written.
///
/// `attribute` is the name the complaint uses, because a configuration with
/// four of these is read by somebody who needs to know which one is wrong.
///
/// Split at the last colon, so that whatever a host is called the port is the
/// part after it.
///
/// # Arguments
///
/// * `attribute` - The attribute's name, for the message.
/// * `stated`    - Its value, as written.
///
/// # Returns
///
/// The host and the port.
///
/// # Errors
///
/// A message if there is no colon, no address before it, or a port after it
/// that is not a whole number from 1 to 65535.
pub fn host_port_of(attribute: &str, stated: &str) -> Result<HostPort, String> {
    host_port(attribute, stated, false)
}

/// Where a ground sends from, as `address:port`: [`host_port_of`], with port
/// 0 allowed to mean any port from that host.
///
/// For `tcs_cmd.send` and `device_command.source_base`, which the vehicle
/// never binds: it only asks where each command came from, with
/// [`came_from`]. A ground that sends from whatever port the system gives
/// it, as Yamcs does, is written with port 0; the vehicle's answer goes back
/// to wherever the command came from, as it always has.
///
/// # Arguments
///
/// * `attribute` - The attribute's name, for the message.
/// * `stated`    - Its value, as written.
///
/// # Returns
///
/// The host and the port, which may be 0.
///
/// # Errors
///
/// A message if there is no colon, no address before it, or a port after it
/// that is not a whole number from 0 to 65535.
pub fn sender_of(attribute: &str, stated: &str) -> Result<HostPort, String> {
    host_port(attribute, stated, true)
}

/// [`host_port_of`] and [`sender_of`], which differ only in whether port 0
/// is allowed.
///
/// # Arguments
///
/// * `attribute` - The attribute's name, for the message.
/// * `stated`    - Its value, as written.
/// * `any_port`  - Whether port 0, any port, is allowed.
///
/// # Returns
///
/// The host and the port.
///
/// # Errors
///
/// What [`host_port_of`] refuses, port 0 only where `any_port` is false.
fn host_port(
    attribute: &str,
    stated: &str,
    any_port: bool,
) -> Result<HostPort, String> {
    // Read as written: a space anywhere in it is refused below, by the
    // address or the port it falls in, rather than trimmed away.
    let said = stated;
    let (address, port) = said.rsplit_once(':').ok_or_else(|| {
        format!(
            "{attribute} \"{said}\" is not an address and a port: it is \
             written as address:port, as 0.0.0.0:4000"
        )
    })?;

    if (address.trim() != address && !address.trim().is_empty())
        || (port.trim() != port && !port.trim().is_empty())
    {
        return Err(format!(
            "{attribute} \"{said}\" has a space around its address or its \
             port; take it out, as \"{}:{}\"",
            address.trim(),
            port.trim()
        ));
    }
    if address.trim().is_empty() {
        return Err(format!(
            "{attribute} \"{said}\" states no address. Every interface is \
             0.0.0.0, which is what a vehicle usually wants"
        ));
    }
    // Digits only: `str::parse` would take a leading `+` too.
    let digits = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    let port: u16 = port.parse().ok().filter(|_| digits).ok_or_else(|| {
        format!(
            "{attribute} \"{said}\" ends in \"{port}\", which is not a port: a \
             port is a whole number between 1 and 65535"
        )
    })?;
    if port == 0 && !any_port {
        return Err(format!(
            "{attribute} \"{said}\" asks for port 0, which is a request for \
             whatever port is free -- and a link nobody can predict the port \
             of is one the other end cannot reach"
        ));
    }

    Ok(HostPort {
        address: address.to_string(),
        port,
    })
}

/// The spacecraft command link, as a file states it.
///
/// One conversation. Over UDP it is two sockets, each named for the end it
/// belongs to and written `address:port`; over a software bus it is two
/// message IDs, one the commands are published under and one the answers
/// are. Both ends are in one file because both ends read this file: a
/// configuration that stated only its own end would leave the other to be
/// told separately, and two places to say one thing is one place for them to
/// disagree.
///
/// Each attribute is `None` in a configuration of the other kind of link,
/// which [`crate::graph::parameters::ci_config_of`] refuses it in by name.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TcsCmdJson {
    /// tcspecial's own socket: it receives commands from the MOC here, and
    /// sends its responses to the MOC from here.
    ///
    /// One socket for both directions, which is what a UDP exchange is -- a
    /// response goes back out of the socket the command arrived on, to the
    /// address it arrived from.
    ///
    /// The protocol is not stated and cannot be: every socket in this
    /// section is UDP. A configuration that could say otherwise would be a
    /// configuration that could say something untrue.
    #[serde(default)]
    pub recv: Option<String>,
    /// The MOC's own socket: it sends commands to tcspecial from here, and
    /// receives tcspecial's responses here.
    ///
    /// The names say which end and which way, which an attribute saying only
    /// *where* a link is does not: a reader is left to work out which of the
    /// two ends it belongs to.
    #[serde(default)]
    pub send: Option<String>,
    /// The message ID commands about the spacecraft are published under, on
    /// a software bus.
    #[serde(default)]
    pub cmd_msgid: Option<String>,
    /// And the one their answers are published under.
    #[serde(default)]
    pub response_msgid: Option<String>,
    /// The APID commands on both command links carry, and their answers,
    /// where the gateway is Yamcs: see [`crate::ccsds`].
    #[serde(default)]
    pub apid: Option<String>,
}

/// The beacon link and its timing, as a file states it.
///
/// Required of every command interpreter configuration, with no defaults:
/// beacons are how the ground knows the spacecraft is alive, so where they
/// come from, where they go and how often is not something to be left to a
/// default that a file silently takes. A device set's `tcspecial` section
/// states them for the set, and the command interpreter's own file states
/// them for a set that has no section.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BeaconJson {
    /// How long between beacons, as a length of time: `5 s`, `500 ms`.
    ///
    /// One grammar for every length of time a configuration states; see
    /// [`crate::graph::parse_interval`]. It was `interval_ms`, a bare count of
    /// milliseconds, and then `interval`, until there were two intervals and
    /// a bare `interval` no longer said which; both are named below so that
    /// a file still writing either is told the name this has now.
    pub default_interval: String,
    /// Named here only to be refused: see [`BeaconJson::default_interval`].
    ///
    /// A file written before the rename would otherwise be told that
    /// `default_interval` is missing, and left to notice that the word it
    /// wrote says the same thing.
    #[serde(default)]
    pub interval: Option<String>,
    /// Named here only to be refused, for the same reason.
    #[serde(default)]
    pub interval_ms: Option<u32>,
    /// How often a beacon is sent across a restart, as a length of time:
    /// from the moment a restart is initiated, and from every start until
    /// the first valid packet from the MOC arrives.
    ///
    /// Required, as the interval is, and for the same reason: across a
    /// restart is when the ground most needs to hear from the vehicle, and
    /// how often it does is not something a file should be silently given.
    /// See "The beacon across a restart" in `docs/tcspecial-design.rst`.
    pub reset_interval: String,
    /// Where beacons originate over UDP, as `address:port`.
    ///
    /// tcspecial makes the socket it sends beacons on out of this: it is the
    /// address and port that socket is bound to, so every beacon leaves from
    /// here.
    #[serde(default)]
    pub send: Option<String>,
    /// And where they are received, as `address:port`.
    ///
    /// tcs-moc makes the socket it receives beacons on out of this: it is the
    /// address and port that socket is bound to, and it is where tcspecial
    /// sends. Plain UDP between two stated ends.
    ///
    /// Beacons went to a multicast group, which bought something real -- any
    /// number of ground stations could join it and neither end needed the
    /// other's address -- and cost two things to get right: a group address
    /// that is nobody's, and an interface attribute saying which wire to join
    /// it on, whose being wrong lost every beacon silently. One named sender
    /// and one named listener is what a configuration can state plainly and a
    /// firewall rule can describe.
    #[serde(default)]
    pub recv: Option<String>,
    /// The message ID the beacon is published under, on a software bus.
    #[serde(default)]
    pub tlm_msgid: Option<String>,
    /// The APID the beacon carries, where the gateway is Yamcs: see
    /// [`crate::ccsds`].
    #[serde(default)]
    pub apid: Option<String>,
}

/// Where a device's telemetry goes, as a file states it.
///
/// Bases and one arithmetic rule. Over UDP each device has a link of its own
/// for its data, and its port on each side is that side's base plus the
/// device's own id -- the position it has in the configuration. Over a
/// software bus it has a message ID of its own, counted from `tlm_base` the
/// same way. One base and a rule rather than an address and a port written on
/// every device: forty devices were forty chances to repeat a port, and a
/// repeated port is two devices whose data arrives interleaved.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeviceTelemetryJson {
    /// Where the telemetry comes from: the base for the vehicle's side of
    /// those links, as `address:port`.
    #[serde(default)]
    pub source_base: Option<String>,
    /// And where it goes: the base for the MOC's side, counted the same way by
    /// the device's id.
    #[serde(default)]
    pub dest_base: Option<String>,
    /// The first of the message IDs it is published under, on a software
    /// bus, counted the same way.
    #[serde(default)]
    pub tlm_base: Option<String>,
    /// The first of the APIDs its packets carry as CCSDS telemetry, where
    /// every packet is a CCSDS Space Packet, counted the same way.
    #[serde(default)]
    pub apid_base: Option<String>,
}

/// The telemetry log, as a file states it.
///
/// Both have defaults, and so does the subsection: a configuration that says
/// nothing about logging runs without one, which is a configuration somebody
/// may mean -- a vehicle with no writable storage -- and the segment size is a
/// tuning choice with a defensible answer, so it has one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LogJson {
    /// Directory holding the log's segment files. The directory must already
    /// exist. Telemetry logging is disabled when this is absent.
    #[serde(default)]
    pub directory: Option<String>,
    /// Payload bytes per segment file. The segment file header is added to
    /// this, so it is the space available for telemetry records.
    #[serde(default = "default_log_segment_bytes")]
    pub segment_size: u32,
}

impl Default for LogJson {
    fn default() -> LogJson {
        LogJson {
            directory: None,
            segment_size: default_log_segment_bytes(),
        }
    }
}

/// Where commands about a node go, as a file states it.
///
/// Over UDP, one socket on each side: a command about a node goes to the
/// vehicle's socket at `dest_base` with nothing added, the node's id being in
/// the message, and the answer comes back on it. Over a software bus, a
/// message ID per node, counted from `cmd_base` by the node's id, and its
/// answers' from `response_base` the same way.
///
/// It was one socket for all of them -- `payload_interface` -- which worked
/// and left one thing undone: nothing said which socket the ground sent from,
/// so tcspecial could not be told what a device command should come from the
/// way it is told about every other link.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeviceCommandJson {
    /// Where node commands come from, as `address:port`: the ground's end,
    /// which the MOC binds.
    #[serde(default)]
    pub source_base: Option<String>,
    /// And where they go: the vehicle's end, which tcspecial binds.
    #[serde(default)]
    pub dest_base: Option<String>,
    /// The first of the message IDs node commands are published under, on a
    /// software bus: node *k*'s at this plus *k*.
    #[serde(default)]
    pub cmd_base: Option<String>,
    /// And the first of their answers', counted the same way.
    #[serde(default)]
    pub response_base: Option<String>,
}

/// The SBN peer the vehicle is on a cFS software bus through, as a file
/// states it: see "cFS: gateway_cfs" in `docs/tcspecial-design.rst`, and
/// [`crate::sbn`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SbnJson {
    /// The SBN release the far end was built from.
    pub release: String,
    /// The hash in the far end's `SBN_IDENT`.
    pub ident: String,
    /// The spacecraft ID SBN identifies both peers by.
    pub spacecraft_id: String,
    /// tcspecial's processor ID.
    pub processor_id: String,
    /// tcspecial's socket, as `address:port`.
    pub local: String,
    /// The far end's, as `address:port`.
    pub peer: String,
    /// The far end's processor ID.
    pub peer_processor_id: String,
    /// The cFS build's `CFE_MISSION_SB_MAX_SB_MSG_SIZE`.
    pub max_message: String,
}

/// The block of message IDs the mission allotted tcspecial, as a file states
/// it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MsgIdRangeJson {
    /// The first.
    pub first: String,
    /// And the last, which is in the block.
    pub last: String,
}

/// How the cFS build counts time, as a file states it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CfeTimeJson {
    /// Its epoch, a UTC date and time.
    pub epoch: String,
    /// `tai` or `utc`.
    pub scale: String,
    /// TAI less UTC, stated where the scale is TAI.
    #[serde(default)]
    pub leap_seconds: Option<String>,
}

/// The file-level form of the command interpreter's configuration
///
/// Most of its entries are subsections -- `tcs_cmd`, `device_telemetry`,
/// `beacon`, `log` and, on a software bus, `sbn`, `msgid_range` and
/// `cfe_time` -- because each is one thing with more than one attribute to
/// it, and a prefix repeated on two or three flat names is a subsection
/// somebody declined to write. The names under one are short for the same
/// reason: `beacon.send` says what `beacon_send` said, and says it where the
/// reader is already looking at the beacon.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CIConfigJson {
    /// What the vehicle answers to, which decides how every link below is
    /// written. Required, with no default, for the reason the links are: a
    /// file given an answer it was never asked for is a vehicle that listens
    /// for commands where nobody sends them.
    pub gateway: crate::gateway::GatewayKind,
    /// The interface the configuration was written for: the digest of the
    /// `xtce/link.xtce` its commands are laid out by, which must be this
    /// build's. Required, with no default: see
    /// [`crate::graph::parameters::interface_of`], which reads it.
    pub interface: crate::InterfaceDigest,
    /// The spacecraft command link: both ends of it.
    pub tcs_cmd: TcsCmdJson,
    /// Where each device's telemetry comes from and goes to.
    pub device_telemetry: DeviceTelemetryJson,
    /// Where commands about a node are taken, which is not the link above.
    ///
    /// A command about a node -- start it, stop it, set an attribute, ask what
    /// it has moved -- arrives here; a command about the spacecraft -- ping
    /// it, arm it, restart it -- arrives on `tcs_cmd`. See
    /// [`crate::CommandType::link`], which is the one table that says which is
    /// which, read by both ends.
    ///
    /// Separate links because what the ground needs in a hurry must never be
    /// queued behind what it asked for at leisure: a RESTART waiting behind a
    /// node's statistics is a spacecraft that cannot be rescued while it is
    /// busy. On a space link these become virtual channels, which is where the
    /// priority between them is really decided; here they are ports, or
    /// message IDs, which is what an IP network or a software bus has to
    /// divide traffic with.
    ///
    /// Required, with no default, for the reason the beacon attributes are:
    /// where commands are taken is not a question to be answered by whatever
    /// a file was silently given.
    pub device_command: DeviceCommandJson,
    /// The beacon link and how often it carries one.
    pub beacon: BeaconJson,
    /// The SBN peer, for a configuration that answers to cFS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sbn: Option<SbnJson>,
    /// The message IDs allotted, for a configuration that answers to cFS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msgid_range: Option<MsgIdRangeJson>,
    /// How cFS counts time, for a configuration that answers to cFS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cfe_time: Option<CfeTimeJson>,
    /// Where the telemetry log is written, and in what sized pieces.
    #[serde(default)]
    pub log: LogJson,
    /// How long a RESTART_ARM licenses a RESTART for, as a length of time:
    /// `20 min`, `90 s`. Absent is [`crate::RESTART_ARM_VALID_DEFAULT`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart_arm_valid: Option<String>,
    /// The file tcspecial keeps what must survive a restart in: whether the
    /// next start is one the ground commanded.
    ///
    /// Required, with no default: where a vehicle keeps state across a power
    /// cycle is a fact about its storage, and a default would be a path that
    /// exists on a desk and not on the vehicle. See "The state file"
    /// in `docs/tcspecial-design.rst`.
    pub state_file: String,
    /// The directory the vehicle keeps configurations in, each under its
    /// checksum, or `None` for a vehicle that keeps none: see
    /// [`crate::store`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configurations: Option<String>,
    /// The fewest configurations provisioning may leave in that directory.
    /// Absent is [`CONFIGURATIONS_KEPT_DEFAULT`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configurations_kept: Option<u32>,
    /// How many starts of the configuration the state file names may end
    /// before a matching CONNECT before it is given up for the confirmed
    /// one. Absent is [`LOAD_TRIALS_DEFAULT`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_trials: Option<u32>,
    /// The stack each node's thread is given, in bytes. Absent is
    /// [`THREAD_STACK_DEFAULT`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_stack: Option<u32>,
    /// The most inputs one consolidator may have, at least
    /// [`MAX_CONSOLIDATOR_INPUTS_LEAST`]. Required: see
    /// [`CIConfig::max_consolidator_inputs`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_consolidator_inputs: Option<u32>,
}

/// The fewest inputs a configuration may let a consolidator have: two, the
/// fewest a consolidator has, since one reading needs nothing put with it.
pub const MAX_CONSOLIDATOR_INPUTS_LEAST: u32 = 2;

/// The stack each node's thread is given where the section does not say,
/// in bytes: 64 KiB, twice the least.
pub const THREAD_STACK_DEFAULT: u32 = 64 * 1024;

/// The least stack a configuration may give a node's thread, in bytes: 32
/// KiB, a little more than the 26 KiB the deepest node thread the tests run
/// reaches in a debug build, which uses more than a release build does. A thread that
/// overflows its stack aborts the process. tcspecial's own threads -- its
/// commands, beacons, signals and segsend -- are not sized by it: theirs is
/// fixed, and larger, since the commands thread reads configurations.
pub const THREAD_STACK_LEAST: u32 = 32 * 1024;

/// How many configurations provisioning keeps at least where the section
/// does not say: two, the one running and one to go back to.
pub const CONFIGURATIONS_KEPT_DEFAULT: u32 = 2;

/// How many starts a configuration is given before it is given up where the
/// section does not say: three, as the design has it.
pub const LOAD_TRIALS_DEFAULT: u32 = 3;

/// How long an arm lasts, from what `restart_arm_valid` says.
///
/// Nought is refused: an arm that lapsed as it was taken would be a vehicle
/// that could never be restarted, which is a configuration nobody means and
/// would find out about only when they needed it.
///
/// # Arguments
///
/// * `said` - `restart_arm_valid`, as written.
///
/// # Returns
///
/// How long an arm lasts.
///
/// # Errors
///
/// A message if it is not a length of time, or is nought.
pub fn restart_arm_valid_of(said: &str) -> Result<Duration, String> {
    let valid = crate::graph::parse_interval(said)
        .map_err(|why| format!("restart_arm_valid: {why}"))?;
    if valid.is_zero() {
        return Err(
            "restart_arm_valid is nought, which is an arm that lapses as it is \
             taken and a vehicle that can never be restarted: give it a length \
             of time, as 20 min"
                .to_string(),
        );
    }
    Ok(valid)
}

/// The links over UDP sockets: what a vehicle that answers to the radio or
/// to F´ binds, and where it takes and sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sockets {
    /// The address the command links are taken on, from `tcs_cmd.recv`.
    pub address: String,
    /// And the port of it, for commands about the spacecraft.
    pub port: u16,
    /// Where the MOC sends commands from and receives responses, from
    /// `tcs_cmd.send`.
    pub moc_cmd_send: HostPort,
    /// The bases the per-device data links are counted from: the vehicle's
    /// side, which the telemetry comes from, and the MOC's, which it goes to.
    /// From [`DeviceTelemetryJson`]; see [`HostPort::at`].
    pub device_source_base: HostPort,
    pub device_dest_base: HostPort,
    /// Where node commands come from, and where they go: the ground's end
    /// and the vehicle's. From [`DeviceCommandJson`].
    pub device_command_source_base: HostPort,
    pub device_command_dest_base: HostPort,
    /// Where beacons originate: tcspecial binds this and sends from it.
    ///
    /// Settled when the file is read rather than where the beacon is sent,
    /// because a beacon goes out on a timer with nobody to report to: an
    /// address that is not one has to be refused while there is still somebody
    /// reading the error.
    pub beacon_send: HostPort,
    /// And where they are received: the MOC binds this and tcspecial sends to
    /// it.
    pub beacon_recv: HostPort,
    /// The APIDs of the beacon and the command links, where every packet is
    /// a CCSDS Space Packet -- a configuration that answers to Yamcs -- and
    /// `None` where none is.
    pub framing: Option<CcsdsFraming>,
}

/// The APIDs of the links the `tcspecial` section states, for a
/// configuration whose packets are CCSDS Space Packets: see
/// [`crate::ccsds`]. What goes through a gateway node is counted from the
/// node's own `apid_base`, and a device's telemetry from
/// `device_telemetry.apid_base`: see [`crate::graph::telemetry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CcsdsFraming {
    /// What the beacon carries, as telemetry: `beacon.apid`.
    pub beacon_apid: u16,
    /// What commands on both command links carry, as telecommands, and
    /// their answers, as telemetry: `tcs_cmd.apid`.
    pub cmd_apid: u16,
    /// What the telemetry of a device nothing touches is counted from by
    /// the device's node id, as its port is: `device_telemetry.apid_base`.
    pub device_apid_base: u16,
}

/// The SBN peer, settled: see [`crate::sbn`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sbn {
    /// The release the far end was built from, which this build speaks.
    pub release: crate::sbn::Release,
    /// The far end's `SBN_IDENT`, which every subscription opens with.
    pub ident: [u8; crate::sbn::IDENT_BYTES],
    /// The spacecraft both peers are on.
    pub spacecraft_id: u32,
    /// tcspecial's processor ID.
    pub processor_id: u32,
    /// tcspecial's socket, which it binds.
    pub local: HostPort,
    /// The far end's, which it announces to and takes from.
    pub peer: HostPort,
    /// The far end's processor ID.
    pub peer_processor_id: u32,
    /// The most a cFS packet may be on that bus.
    pub max_message: u32,
}

/// The links over a cFS software bus: one SBN peer, and message IDs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bus {
    /// The peer.
    pub sbn: Sbn,
    /// The block of message IDs allotted tcspecial, first and last.
    pub first: u16,
    pub last: u16,
    /// Commands about the spacecraft, and their answers.
    pub cmd_msgid: u16,
    pub response_msgid: u16,
    /// Where node commands and their answers are counted from, by the node's
    /// id.
    pub cmd_base: u16,
    pub response_base: u16,
    /// Where the telemetry of a device nothing touches is counted from.
    pub tlm_base: u16,
    /// The beacon's.
    pub beacon_msgid: u16,
    /// How cFS counts time, which every telemetry packet is stamped in.
    pub cfe_time: crate::cfs::CfeTime,
}

/// How the vehicle reaches what it answers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Links {
    /// UDP sockets: the radio, and F´.
    Sockets(Sockets),
    /// A cFS software bus.
    Bus(Bus),
}

/// Command interpreter configuration
#[derive(Debug, Clone)]
pub struct CIConfig {
    /// How the links are reached, as the gateway kind decides.
    pub links: Links,
    pub beacon_interval: Duration,
    /// How often beacons go across a restart: `beacon.reset_interval`.
    pub reset_interval: Duration,
    /// Directory holding the telemetry log's segment files, or `None` to
    /// run without a telemetry log.
    pub log_dir: Option<String>,
    /// Payload bytes per segment file, not counting the segment file header.
    pub log_segment_bytes: u32,
    /// How long after a RESTART_ARM a RESTART with its key is taken.
    pub restart_arm_valid: Duration,
    /// What the vehicle answers to.
    pub gateway: crate::gateway::GatewayKind,
    /// The interface the configuration was written for, which is this
    /// build's: `interface`.
    pub interface: crate::InterfaceDigest,
    /// Where what must survive a restart is kept: `state_file`.
    pub state_file: String,
    /// Where configurations are kept: `configurations`, or `None`.
    pub configurations: Option<String>,
    /// The fewest configurations kept: `configurations_kept`.
    pub configurations_kept: u32,
    /// How many unconfirmed starts a configuration is given:
    /// `load_trials`.
    pub load_trials: u32,
    /// The stack each node's thread is given, in bytes: `thread_stack`.
    pub thread_stack: u32,
    /// The most inputs one consolidator may have: `max_consolidator_inputs`.
    ///
    /// Stated by every configuration, with no default, as its links are: a
    /// configuration that has not been asked how large a consolidation may
    /// grow has not answered it. 32 is what is suggested -- their states
    /// then take 64 bits -- and more readings than that are better served by
    /// a second consolidator than by a larger one.
    pub max_consolidator_inputs: u32,
}

impl CIConfig {
    /// The UDP sockets, for a configuration whose links are sockets.
    ///
    /// # Returns
    ///
    /// The sockets, or `None` for one that answers over a software bus.
    pub fn sockets(&self) -> Option<&Sockets> {
        match &self.links {
            Links::Sockets(sockets) => Some(sockets),
            Links::Bus(_) => None,
        }
    }

    /// The software bus, for a configuration that answers over one.
    ///
    /// # Returns
    ///
    /// The bus, or `None` for one whose links are sockets.
    pub fn bus(&self) -> Option<&Bus> {
        match &self.links {
            Links::Bus(bus) => Some(bus),
            Links::Sockets(_) => None,
        }
    }
}

/// Reads a message ID the section states.
///
/// # Arguments
///
/// * `name` - The attribute's flat name, for the message.
/// * `said` - Its value, as written.
///
/// # Returns
///
/// The message ID.
///
/// # Errors
///
/// A message naming the attribute, if it is not a whole number of sixteen
/// bits.
pub fn msgid_of(name: &str, said: &str) -> Result<u16, String> {
    crate::whole::whole_u32(said)
        .map_err(|why| format!("{name}: {why}"))
        .and_then(|value| {
            u16::try_from(value).map_err(|_| {
                format!(
                    "{name} is {}, and a message ID is sixteen bits, at most \
                     0xFFFF",
                    said
                )
            })
        })
}

/// Reads an APID: a whole number of eleven bits, decimal or with `0x`.
///
/// # Arguments
///
/// * `name` - The attribute's name, for the message.
/// * `said` - Its value, as written.
///
/// # Returns
///
/// The APID.
///
/// # Errors
///
/// A message naming the attribute, if it is not a whole number or is past
/// [`crate::ccsds::MAX_APID`].
pub fn apid_of(name: &str, said: &str) -> Result<u16, String> {
    let value = crate::whole::whole_u32(said)
        .map_err(|why| format!("{name}: {why}"))?;
    u16::try_from(value)
        .ok()
        .and_then(|apid| crate::ccsds::apid(apid).ok())
        .ok_or_else(|| {
            format!(
                "{name} is {}, and an APID is eleven bits, 0 to {:#x}: give \
                 one in that range",
                said,
                crate::ccsds::MAX_APID
            )
        })
}

/// Reads one of the whole numbers SBN identifies peers by.
fn sbn_number(name: &str, said: &str) -> Result<u32, String> {
    crate::whole::whole_u32(said).map_err(|why| format!("{name}: {why}"))
}

impl CIConfigJson {
    /// Settles the command interpreter's configuration from what the file says.
    ///
    /// # Returns
    ///
    /// The configuration, its addresses parsed and its lengths of time read.
    ///
    /// # Errors
    ///
    /// A message naming the attribute, if an address is not an
    /// `address:port`, a message ID is not one, a beacon interval is written
    /// with a retired name, is not a length of time or is out of range,
    /// `restart_arm_valid` is not a length of time or is nought, `state_file`
    /// is empty, `tcs_cmd.recv` and `device_command.dest_base` are one
    /// socket, or what the SBN peer, the allotment or cFE's time say is not
    /// sound.
    pub fn to_ci_config(&self) -> Result<CIConfig, String> {
        let links = match self.gateway.on_bus() {
            false => Links::Sockets(self.sockets()?),
            true => Links::Bus(self.bus()?),
        };

        // The attribute's old names, said by name rather than by its
        // absence.
        if self.beacon.interval_ms.is_some() {
            return Err(
                "beacon.interval_ms is beacon.default_interval now, and is a \
                 length of time: 5 s rather than 5000"
                    .to_string(),
            );
        }
        if self.beacon.interval.is_some() {
            return Err(
                "beacon.interval is beacon.default_interval now, beside \
                 beacon.reset_interval: rename it"
                    .to_string(),
            );
        }
        // A length of time, which is what a beacon is sent on, and one the
        // beacon thread can add to the time now: see too_long_to_time.
        let beacon_interval =
            crate::graph::parse_interval(&self.beacon.default_interval)
                .map_err(|why| format!("beacon.default_interval: {why}"))?;
        too_long_to_time(beacon_interval)
            .map_err(|why| format!("beacon.default_interval: {why}"))?;

        let reset_interval =
            reset_interval_of(&self.beacon.reset_interval, beacon_interval)?;
        if self.state_file.trim().is_empty() {
            return Err(
                "state_file is empty: give the path of the file tcspecial \
                 keeps what must survive a restart in, on storage that \
                 survives a power cycle"
                    .to_string(),
            );
        }

        Ok(CIConfig {
            links,
            beacon_interval,
            reset_interval,
            log_dir: self.log.directory.clone(),
            log_segment_bytes: self.log.segment_size,
            restart_arm_valid: match &self.restart_arm_valid {
                Some(said) => restart_arm_valid_of(said)?,
                None => crate::RESTART_ARM_VALID_DEFAULT,
            },
            gateway: self.gateway,
            interface: self.interface,
            state_file: self.state_file.trim().to_string(),
            configurations: self.configurations.clone(),
            configurations_kept: self
                .configurations_kept
                .unwrap_or(CONFIGURATIONS_KEPT_DEFAULT),
            load_trials: self.load_trials.unwrap_or(LOAD_TRIALS_DEFAULT),
            thread_stack: self.thread_stack.unwrap_or(THREAD_STACK_DEFAULT),
            max_consolidator_inputs: self.max_consolidator_inputs.ok_or_else(
                || {
                    "max_consolidator_inputs is not stated, and it has no \
                     default: say how many inputs one consolidator may have \
                     -- 32 is suggested"
                        .to_string()
                },
            )?,
        })
    }

    /// Settles the links of a configuration whose links are UDP sockets.
    ///
    /// # Returns
    ///
    /// Where each link's socket is: the command interpreter's, the beacon's
    /// and the bases each node's links are counted from.
    ///
    /// # Errors
    ///
    /// A message naming the attribute, for one not stated or not an
    /// `address:port`, and for `tcs_cmd.recv` and
    /// `device_command.dest_base` being one socket.
    fn sockets(&self) -> Result<Sockets, String> {
        let socket = |name: &str, said: &Option<String>| {
            let said = said.as_deref().ok_or_else(|| {
                format!(
                    "{name} is not stated, and a configuration whose gateway \
                     is {} must state it",
                    self.gateway
                )
            })?;
            host_port_of(name, said)
        };
        // Where the ground sends commands from, which the vehicle never
        // binds: port 0 is any port from that host. See `sender_of`.
        let sender = |name: &str, said: &Option<String>| {
            let said = said.as_deref().ok_or_else(|| {
                format!(
                    "{name} is not stated, and a configuration whose gateway \
                     is {} must state it",
                    self.gateway
                )
            })?;
            sender_of(name, said)
        };
        let command = socket("tcs_cmd.recv", &self.tcs_cmd.recv)?;
        let (address, port) = (command.address, command.port);
        let device_command_source_base = sender(
            "device_command.source_base",
            &self.device_command.source_base,
        )?;
        let device_command_dest_base =
            socket("device_command.dest_base", &self.device_command.dest_base)?;
        let moc_cmd_send = sender("tcs_cmd.send", &self.tcs_cmd.send)?;
        let device_source_base = socket(
            "device_telemetry.source_base",
            &self.device_telemetry.source_base,
        )?;
        let device_dest_base = socket(
            "device_telemetry.dest_base",
            &self.device_telemetry.dest_base,
        )?;
        let beacon_send = socket("beacon.send", &self.beacon.send)?;
        let beacon_recv = socket("beacon.recv", &self.beacon.recv)?;
        let framing = self.framing()?;

        // One socket cannot be two links. A file that put both at the same
        // place would describe a split it has not made, and the half that
        // bound second would fail at startup with the other half's address.
        //
        // The whole interface and not only the port, now that each says where
        // it is: two links may share a port on different interfaces, which is
        // a configuration somebody may mean.
        if device_command_dest_base.address == address
            && device_command_dest_base.port == port
        {
            return Err(format!(
                "tcs_cmd.recv and device_command.dest_base are both \
                 {address}:{port}, and the two links cannot be one socket: \
                 spacecraft commands are taken on the one and node commands \
                 on the other"
            ));
        }

        Ok(Sockets {
            address,
            port,
            moc_cmd_send,
            device_source_base,
            device_dest_base,
            device_command_source_base,
            device_command_dest_base,
            beacon_send,
            beacon_recv,
            framing,
        })
    }

    /// Settles the APIDs of a configuration whose packets are CCSDS Space
    /// Packets, and says there are none for one whose are not.
    ///
    /// # Returns
    ///
    /// The beacon's and the command links' APIDs, and the base a device's
    /// telemetry's is counted from, where the gateway frames its packets;
    /// `None` where it does not.
    ///
    /// # Errors
    ///
    /// A message naming the attribute, for one not stated where it must be,
    /// stated where it must not be, or not an APID, and for the two being
    /// one APID.
    fn framing(&self) -> Result<Option<CcsdsFraming>, String> {
        let stated = [
            ("beacon.apid", &self.beacon.apid),
            ("tcs_cmd.apid", &self.tcs_cmd.apid),
            (
                "device_telemetry.apid_base",
                &self.device_telemetry.apid_base,
            ),
        ];
        if !self.gateway.framed() {
            // Refused rather than ignored: an APID in a file whose packets
            // carry none is somebody expecting a header that is not there.
            if let Some((name, _)) = stated.iter().find(|(_, said)| {
                said.as_deref().is_some_and(|said| !said.trim().is_empty())
            }) {
                return Err(format!(
                    "{name} is said only where the gateway is yamcs, whose \
                     packets carry CCSDS headers, and this configuration's \
                     is {}: take it out",
                    self.gateway
                ));
            }
            return Ok(None);
        }
        let apid = |name: &str, said: &Option<String>| {
            let said = said.as_deref().ok_or_else(|| {
                format!(
                    "{name} is not stated, and a configuration whose gateway \
                     is {} must state it: the APID, 0 to {:#x}",
                    self.gateway,
                    crate::ccsds::MAX_APID
                )
            })?;
            apid_of(name, said)
        };
        let beacon_apid = apid("beacon.apid", &self.beacon.apid)?;
        let cmd_apid = apid("tcs_cmd.apid", &self.tcs_cmd.apid)?;
        // A base, which each device's node id counts on from: whether
        // what is counted is an APID, and used once, is a question for when
        // the nodes are known -- crate::graph::telemetry::apids.
        let device_apid_base = apid(
            "device_telemetry.apid_base",
            &self.device_telemetry.apid_base,
        )?;
        // The beacon is telemetry and so are the answers, so a ground
        // station reading both under one APID could not tell a beacon from
        // an answer.
        if beacon_apid == cmd_apid {
            return Err(format!(
                "beacon.apid and tcs_cmd.apid are both {beacon_apid:#x}, and \
                 the beacon and the commands' answers would be one stream \
                 to the ground: give one of them another APID"
            ));
        }
        Ok(Some(CcsdsFraming {
            beacon_apid,
            cmd_apid,
            device_apid_base,
        }))
    }

    /// Settles the links of a configuration that answers over a software
    /// bus: the SBN peer, the allotment, the message IDs and cFE's time.
    ///
    /// What can be checked without the nodes is checked here: each message
    /// ID is one, and each one stated is inside the allotment and of the
    /// type its use needs. What is counted from a base by a node's id is
    /// checked where the nodes are known: see
    /// [`crate::graph::telemetry::msgids`].
    ///
    /// # Returns
    ///
    /// The bus's settled links: the peer, the allotment, every message ID
    /// and base, and cFE's time.
    ///
    /// # Errors
    ///
    /// A message naming the attribute, for one not stated or not sound.
    fn bus(&self) -> Result<Bus, String> {
        let missing = |name: &str| {
            format!(
                "{name} is not stated, and a configuration whose gateway is \
                 cfs must state it"
            )
        };
        let sbn = self.sbn.as_ref().ok_or_else(|| missing("sbn"))?;
        let processor_id = sbn_number("sbn.processor_id", &sbn.processor_id)?;
        let peer_processor_id =
            sbn_number("sbn.peer_processor_id", &sbn.peer_processor_id)?;
        if processor_id == peer_processor_id {
            return Err(format!(
                "sbn.processor_id and sbn.peer_processor_id are both \
                 {processor_id}, and SBN tells its peers apart by processor \
                 ID: give tcspecial a processor ID of its own, the one the \
                 far end's SBN table lists it with"
            ));
        }
        let max_message = sbn_number("sbn.max_message", &sbn.max_message)?;
        let smallest = crate::cfs::HEADER_BYTES as u32;
        if max_message <= smallest {
            return Err(format!(
                "sbn.max_message is {max_message}, which leaves no room for \
                 anything after a cFS packet's headers: give the cFS build's \
                 CFE_MISSION_SB_MAX_SB_MSG_SIZE, which is 32768 in cFE's \
                 example"
            ));
        }
        let local = host_port_of("sbn.local", &sbn.local)?;
        let peer = host_port_of("sbn.peer", &sbn.peer)?;
        let sbn = Sbn {
            release: crate::sbn::release_of(&sbn.release)?,
            ident: crate::sbn::ident_of(&sbn.ident)?,
            spacecraft_id: sbn_number("sbn.spacecraft_id", &sbn.spacecraft_id)?,
            processor_id,
            local,
            peer,
            peer_processor_id,
            max_message,
        };

        let range = self
            .msgid_range
            .as_ref()
            .ok_or_else(|| missing("msgid_range"))?;
        let first = msgid_of("msgid_range.first", &range.first)?;
        let last = msgid_of("msgid_range.last", &range.last)?;
        if last < first {
            return Err(format!(
                "msgid_range runs from {first:#06x} to {last:#06x}, which is \
                 backwards: first is the lowest message ID allotted and last \
                 the highest"
            ));
        }
        let allotted = MsgIdRange { first, last };

        // A stated message ID: one, in the allotment, and a command's or
        // telemetry's as its use is.
        let stated = |name: &str, said: &Option<String>, command: bool| {
            let said = said.as_deref().ok_or_else(|| missing(name))?;
            let msgid = msgid_of(name, said)?;
            allotted.holds(name, msgid, command)?;
            Ok::<u16, String>(msgid)
        };
        let cmd_msgid =
            stated("tcs_cmd.cmd_msgid", &self.tcs_cmd.cmd_msgid, true)?;
        let response_msgid = stated(
            "tcs_cmd.response_msgid",
            &self.tcs_cmd.response_msgid,
            false,
        )?;
        let cmd_base = stated(
            "device_command.cmd_base",
            &self.device_command.cmd_base,
            true,
        )?;
        let response_base = stated(
            "device_command.response_base",
            &self.device_command.response_base,
            false,
        )?;
        let tlm_base = stated(
            "device_telemetry.tlm_base",
            &self.device_telemetry.tlm_base,
            false,
        )?;
        let beacon_msgid =
            stated("beacon.tlm_msgid", &self.beacon.tlm_msgid, false)?;

        let time = self.cfe_time.as_ref().ok_or_else(|| missing("cfe_time"))?;
        let epoch = crate::cfs::epoch_of(&time.epoch)
            .map_err(|why| format!("cfe_time.epoch: {why}"))?;
        let scale = match (time.scale.as_str(), &time.leap_seconds) {
            ("tai", Some(leap)) => crate::cfs::Scale::Tai {
                leap_seconds: crate::whole::whole_u32(leap)
                    .map_err(|why| format!("cfe_time.leap_seconds: {why}"))?,
            },
            ("tai", None) => {
                return Err("cfe_time.scale is tai, so cfe_time.leap_seconds \
                     must say how far TAI is ahead of UTC: 37 since 2017"
                    .to_string())
            }
            ("utc", None) => crate::cfs::Scale::Utc,
            ("utc", Some(_)) => {
                return Err("cfe_time.scale is utc, which counts no leap \
                     seconds: take cfe_time.leap_seconds out"
                    .to_string())
            }
            (other, _) => {
                return Err(format!(
                    "cfe_time.scale is \"{other}\", which is not a time \
                     scale: say tai or utc, as the cFS build's \
                     CFE_MISSION_TIME_CFG_DEFAULT_TAI has it"
                ))
            }
        };

        Ok(Bus {
            sbn,
            first,
            last,
            cmd_msgid,
            response_msgid,
            cmd_base,
            response_base,
            tlm_base,
            beacon_msgid,
            cfe_time: crate::cfs::CfeTime { epoch, scale },
        })
    }
}

/// The block of message IDs allotted tcspecial, which every one it uses is
/// held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgIdRange {
    /// The first.
    pub first: u16,
    /// And the last.
    pub last: u16,
}

impl MsgIdRange {
    /// Refuses a message ID outside the block, or one of the wrong type for
    /// its use.
    ///
    /// # Arguments
    ///
    /// * `what`    - What the message ID is, for the message: the attribute,
    ///               or what it was counted for.
    /// * `msgid`   - The message ID.
    /// * `command` - Whether it is a command's (`true`) or telemetry's.
    ///
    /// # Returns
    ///
    /// `Ok(())` where it is in the block and of the right type.
    ///
    /// # Errors
    ///
    /// A message naming `what`, the message ID and the block.
    pub fn holds(
        &self,
        what: &str,
        msgid: u16,
        command: bool,
    ) -> Result<(), String> {
        if msgid < self.first || msgid > self.last {
            return Err(format!(
                "{what} is message ID {msgid:#06x}, outside msgid_range, \
                 {:#06x} to {:#06x}, the block the mission allotted \
                 tcspecial: an ID outside it may be another application's",
                self.first, self.last
            ));
        }
        if crate::cfs::is_command(msgid) != command {
            return Err(format!(
                "{what} is message ID {msgid:#06x}, which cFE reads as {}, \
                 and it is {}: in cFE's version 2 mapping a command's ID has \
                 0x80 set and telemetry's has it clear",
                if command { "telemetry" } else { "a command" },
                if command {
                    "a command's"
                } else {
                    "telemetry's"
                },
            ));
        }
        Ok(())
    }
}

/// Refuses a length of time longer than 2^64 - 1 microseconds, about
/// 585,000 years.
///
/// The beacon thread adds its interval to the time now to know when to send
/// next, and the sum overflows -- which panics -- for an interval long
/// enough. Refused where the file is read, at a length far past any
/// mission's and well short of that, rather than found by the vehicle.
///
/// # Arguments
///
/// * `interval` - The length of time.
///
/// # Returns
///
/// `Ok(())` if it is no longer than that.
///
/// # Errors
///
/// A message saying it is too long.
fn too_long_to_time(interval: Duration) -> Result<(), String> {
    if u64::try_from(interval.as_micros()).is_err() {
        return Err("longer than tcspecial can time, which is 2^64 - 1 \
             microseconds, about 585,000 years"
            .to_string());
    }
    Ok(())
}

/// How often beacons go across a restart, from what
/// `beacon.reset_interval` says and the `beacon.default_interval` it must not
/// be longer than.
///
/// Nought is refused, as it is for an arm: a vehicle that beaconed every
/// nought seconds would flood the link at the moment the ground most needs
/// it. Longer than the interval is refused too, because the point of it is
/// that a restart is heard about sooner than a beacon would otherwise come,
/// and one that made the ground wait longer is a configuration nobody means.
///
/// # Arguments
///
/// * `said`            - `beacon.reset_interval`, as written.
/// * `beacon_interval` - `beacon.default_interval`, read already.
///
/// # Returns
///
/// How often beacons go across a restart.
///
/// # Errors
///
/// A message if it is not a length of time, is too long for the protocol,
/// is nought, or is longer than `beacon_interval`.
pub fn reset_interval_of(
    said: &str,
    beacon_interval: Duration,
) -> Result<Duration, String> {
    let interval = crate::graph::parse_interval(said)
        .map_err(|why| format!("beacon.reset_interval: {why}"))?;
    too_long_to_time(interval)
        .map_err(|why| format!("beacon.reset_interval: {why}"))?;
    if interval.is_zero() {
        return Err("beacon.reset_interval is nought, which is a vehicle \
             beaconing as fast as it can across every restart: give it a \
             length of time, as 1 s"
            .to_string());
    }
    if interval > beacon_interval {
        return Err(format!(
            "beacon.reset_interval is {said}, longer than \
             beacon.default_interval: across a restart the beacon is meant to \
             come sooner, not later, so make it no longer than {:?}",
            beacon_interval
        ));
    }
    Ok(interval)
}

/// Result status for command responses
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum CommandStatus {
    Success,
    Failure,
    InvalidCommand,
    InvalidParameter,
    NotArmed,
    NotFound,
    AlreadyExists,
    Timeout,
    /// The command is older than one this start of tcspecial has already
    /// taken -- overtaken on the link, or sent by a ground station whose
    /// count has gone back -- and nothing in it was acted on. The answer to
    /// a CONNECT says the newest one taken, which is where a station whose
    /// count has gone back starts again. See
    /// [`crate::CommandType::always_taken`].
    Stale,
    /// The command was not acted on, because this start of tcspecial has
    /// not taken a CONNECT whose configuration checksum is the one it is
    /// running since it started, or has taken a RESTART since: until then
    /// the configurations at the two ends have not been matched, and only
    /// the commands [`crate::CommandType::taken_unmatched`] names are taken.
    Unmatched,
    /// A status this build does not know, by its number on the link.
    ///
    /// The numbers above keep their meanings for ever and new ones may be
    /// added, so a vehicle of a later build can answer with one a station
    /// of this build has never heard of. It is a refusal all the same --
    /// nothing but `Success` says a command was done -- and the station says
    /// so with the number, rather than taking the answer for one it cannot
    /// read and the command for lost.
    Unknown(u8),
}

impl CommandStatus {
    pub fn is_success(&self) -> bool {
        matches!(self, CommandStatus::Success)
    }

    /// Gives the status's number on the link.
    ///
    /// The one table of them, read by the link's packing, by the C/C++
    /// library and by whatever shows a status: `xtce/fixed-sha256.xtce` and
    /// `xtce/link.xtce` give the same numbers, and a test in [`crate::link`]
    /// holds the three to each other.
    ///
    /// # Returns
    ///
    /// The number: 0 Success, 1 Failure, 2 InvalidCommand, 3
    /// InvalidParameter, 4 NotArmed, 5 NotFound, 6 AlreadyExists, 7 Timeout,
    /// 9 Stale, 10 Unmatched, or an unknown status's own. 8 is not used: it
    /// was WrongGeneration, when a command carried a generation.
    pub fn number(self) -> u8 {
        match self {
            CommandStatus::Success => 0,
            CommandStatus::Failure => 1,
            CommandStatus::InvalidCommand => 2,
            CommandStatus::InvalidParameter => 3,
            CommandStatus::NotArmed => 4,
            CommandStatus::NotFound => 5,
            CommandStatus::AlreadyExists => 6,
            CommandStatus::Timeout => 7,
            CommandStatus::Stale => 9,
            CommandStatus::Unmatched => 10,
            CommandStatus::Unknown(number) => number,
        }
    }

    /// Reads a status from its number on the link: [`CommandStatus::number`]
    /// the other way.
    ///
    /// # Arguments
    ///
    /// * `number` - The status's number.
    ///
    /// # Returns
    ///
    /// The status, [`CommandStatus::Unknown`] for a number this build does
    /// not know.
    pub fn of_number(number: u8) -> CommandStatus {
        match number {
            0 => CommandStatus::Success,
            1 => CommandStatus::Failure,
            2 => CommandStatus::InvalidCommand,
            3 => CommandStatus::InvalidParameter,
            4 => CommandStatus::NotArmed,
            5 => CommandStatus::NotFound,
            6 => CommandStatus::AlreadyExists,
            7 => CommandStatus::Timeout,
            9 => CommandStatus::Stale,
            10 => CommandStatus::Unmatched,
            other => CommandStatus::Unknown(other),
        }
    }
}

/// Says a status as a station shows it: its name, or for one this build does
/// not know, that it is a refusal and its number.
impl std::fmt::Display for CommandStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CommandStatus::Unknown(number) => write!(
                f,
                "refused, for a reason this build cannot name (status \
                 {number})"
            ),
            known => write!(f, "{known:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use tcsos::time::Duration;

    use super::{apid_of, msgid_of};

    /// A message ID or an APID is exactly a number: one with a space around
    /// it is refused, as every whole number is, rather than trimmed (trimmed
    /// before 2026-12-16).
    #[test]
    fn an_id_with_a_space_around_it_is_refused() {
        assert_eq!(msgid_of("beacon.tlm_msgid", "0x0880"), Ok(0x0880));
        assert!(msgid_of("beacon.tlm_msgid", " 0x0880").is_err());
        assert_eq!(apid_of("beacon.apid", "100"), Ok(100));
        assert!(apid_of("beacon.apid", "100 ").is_err());
    }

    /// A datagram is taken only from the socket the configuration names.
    ///
    /// Four programs ask this of four links -- a beacon, a command, a
    /// response, a device's telemetry -- so the rule is here and not in any
    /// of them. What it has to get right is the wildcard: a link bound to
    /// every interface sends from whichever one the route chose, so there is
    /// nothing written down to compare the address with and only the port can
    /// be asked about.
    #[test]
    fn a_datagram_is_taken_only_from_where_the_configuration_says() {
        use super::*;
        use tcsos::net::SocketAddr;

        let at = |text: &str| text.parse::<SocketAddr>().expect(text);
        let stated = |address: &str, port: u16| HostPort {
            address: address.to_string(),
            port,
        };

        // The plain case: one host, one port, both as written.
        assert!(came_from(&stated("127.0.0.1", 4100), &at("127.0.0.1:4100")));
        // The port is asked about always.
        assert!(!came_from(
            &stated("127.0.0.1", 4100),
            &at("127.0.0.1:4101")
        ));
        // And the address, where the configuration names one.
        assert!(!came_from(&stated("127.0.0.1", 4100), &at("10.0.0.1:4100")));
        // The names that mean this host are one host, as they are everywhere
        // else in these rules.
        assert!(came_from(&stated("localhost", 4100), &at("127.0.0.1:4100")));

        // Every interface: the port is all there is to go on, which is the
        // shipped case -- 0.0.0.0:5550 sends beacons that arrive from
        // whichever interface carried them.
        assert!(came_from(&stated("0.0.0.0", 5550), &at("127.0.0.1:5550")));
        assert!(came_from(&stated("0.0.0.0", 5550), &at("10.0.0.1:5550")));
        assert!(!came_from(&stated("0.0.0.0", 5550), &at("127.0.0.1:5551")));

        // Port 0: any port from that host, as a ground that sends from
        // whatever port the system gives it is written. The host is still
        // asked about.
        assert!(came_from(&stated("127.0.0.1", 0), &at("127.0.0.1:40000")));
        assert!(came_from(&stated("localhost", 0), &at("127.0.0.1:1")));
        assert!(!came_from(&stated("127.0.0.1", 0), &at("10.0.0.1:40000")));
        assert!(came_from(&stated("0.0.0.0", 0), &at("10.0.0.1:40000")));
    }

    /// A sender may be written with port 0, any port; a socket the vehicle
    /// binds or sends to may not.
    #[test]
    fn only_a_sender_may_be_any_port() {
        assert_eq!(
            sender_of("tcs_cmd.send", "127.0.0.1:0"),
            Ok(HostPort {
                address: "127.0.0.1".to_string(),
                port: 0,
            })
        );
        let why = host_port_of("tcs_cmd.recv", "127.0.0.1:0")
            .expect_err("port 0 bound");
        assert!(why.contains("port 0"), "{why}");
        assert!(sender_of("tcs_cmd.send", "127.0.0.1:65536").is_err());
        assert!(sender_of("tcs_cmd.send", "127.0.0.1").is_err());
    }

    /// An address and port are read as written: a space anywhere around
    /// either part, or a sign on the port, is refused rather than trimmed.
    #[test]
    fn an_address_and_port_with_a_space_are_refused() {
        assert!(host_port_of("tcs_cmd.recv", "127.0.0.1:4000").is_ok());
        for wrong in [
            " 127.0.0.1:4000",
            "127.0.0.1:4000 ",
            "127.0.0.1 :4000",
            "127.0.0.1: 4000",
            "127.0.0.1:+4000",
        ] {
            assert!(
                host_port_of("tcs_cmd.recv", wrong).is_err(),
                "{wrong:?} was read"
            );
        }
        let why = host_port_of("tcs_cmd.recv", " 127.0.0.1:4000 ")
            .expect_err("a space around it");
        assert!(why.contains("as \"127.0.0.1:4000\""), "{why}");
    }

    /// Every kind of endpoint makes its own kind of handler.
    ///
    /// Written out one by one rather than derived, because this is the
    /// agreement between the ground and the spacecraft about what a START_DH
    /// may say: a kind added here and nowhere else would have the ground
    /// asking for something tcspecial would refuse.
    #[test]
    fn an_endpoint_makes_the_kind_of_handler_it_is() {
        use super::*;

        let network = EndpointConfig::Network(NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: "127.0.0.1".to_string(),
            port: 5000,
        });
        assert_eq!(network.kind(), DHType::Network);

        let device = EndpointConfig::DeviceFile(DeviceFileConfig {
            path: "/dev/urandom".to_string(),
        });
        assert_eq!(device.kind(), DHType::DeviceFile);

        let serial = EndpointConfig::Serial(SerialConfig {
            path: "/dev/ttyS0".to_string(),
            datarate: 9600,
            parity: Parity::None,
            stop_bits: StopBits::One,
            byte_length: 8,
            rs485: None,
        });
        assert_eq!(serial.kind(), DHType::Serial);

        let i2c = EndpointConfig::I2c(I2cConfig {
            bus: "/dev/i2c-1".to_string(),
            address: 0x48,
            ten_bit: false,
            pec: false,
            setup: Vec::new(),
            reads: Vec::new(),
        });
        assert_eq!(i2c.kind(), DHType::I2c);

        let spi = EndpointConfig::Spi(SpiConfig {
            path: "/dev/spidev0.0".to_string(),
            max_speed: 1_000_000,
            mode: SpiMode::Mode0,
            bits_per_word: 8,
            bit_order: BitOrder::MsbFirst,
            cs_active: CsActive::Low,
        });
        assert_eq!(spi.kind(), DHType::Spi);
    }

    use super::*;

    #[test]
    fn test_timestamp_now() {
        let ts = Timestamp::now();
        assert!(
            !ts.clock_failed(),
            "the clock on the machine running this reads"
        );
        assert!(
            ts.micros > 0,
            "microseconds since the epoch, and it is not 1970"
        );
    }

    /// A time goes on the wire as eight bytes, most significant first, and
    /// comes back.
    ///
    /// The byte order written out by hand rather than taken from
    /// `to_be_bytes` on both sides, which would pass whichever order it used:
    /// this is the format the ground has to agree with, so the test states it.
    #[test]
    fn a_time_is_eight_big_endian_bytes() {
        let at = Timestamp {
            micros: 0x0807_0605_0403_0201,
        };
        assert_eq!(
            at.to_be_bytes(),
            [0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01],
            "most significant byte first"
        );
        assert_eq!(Timestamp::from_be_bytes(at.to_be_bytes()), at);

        // All ones is the clock fault, and it survives the round trip: a
        // ground station has to be able to read it as what it is.
        assert_eq!(Timestamp::CLOCK_FAULT.to_be_bytes(), [0xFF; 8]);
        assert_eq!(
            Timestamp::from_be_bytes([0xFF; 8]),
            Timestamp::CLOCK_FAULT,
            "all ones read back as the clock fault"
        );
        assert!(Timestamp::from_be_bytes([0xFF; 8]).clock_failed());

        // And the epoch itself is a real time, which is why nought is not
        // what a clock fault sends.
        assert!(!Timestamp { micros: 0 }.clock_failed());
    }

    /// The beacon and reset intervals may be as long as 2^64 - 1
    /// microseconds, well past the 49.7 days that four bytes of
    /// milliseconds would allow, and no longer.
    #[test]
    fn an_interval_is_as_long_as_eight_bytes_of_microseconds() {
        let hundred_days = Duration::from_secs(100 * 86_400);
        assert!(too_long_to_time(hundred_days).is_ok());
        assert_eq!(reset_interval_of("100 d", hundred_days), Ok(hundred_days));
        let most = Duration::from_micros(u64::MAX);
        assert!(too_long_to_time(most).is_ok());
        assert!(too_long_to_time(most + Duration::from_micros(1)).is_err());
    }

    /// A clock that cannot be read says so, however it failed.
    #[test]
    fn a_clock_that_cannot_be_read_says_so() {
        use tcsos::time::{Duration, SystemTime, UNIX_EPOCH};

        // Set to before the epoch.
        assert_eq!(
            Timestamp::at(UNIX_EPOCH - Duration::from_secs(1)),
            Timestamp::CLOCK_FAULT
        );
        // Set so far ahead that microseconds since the epoch will not fit.
        assert_eq!(
            Timestamp::at(UNIX_EPOCH + Duration::from_secs(1 << 60)),
            Timestamp::CLOCK_FAULT
        );
        // And a clock that reads is not a fault.
        assert!(!Timestamp::at(SystemTime::now()).clock_failed());

        // Shown as a time nobody can vouch for, in both the places a time is
        // shown: no number, and the panels' own placeholder.
        assert_eq!(Timestamp::CLOCK_FAULT.to_string(), "no clock");
        assert_eq!(Timestamp::CLOCK_FAULT.time_of_day(), NO_TRANSFER_TIME);
    }

    /// An elapsed time comes from the two timestamps, and refuses to be
    /// guessed at.
    #[test]
    fn an_elapsed_time_needs_two_clocks_that_read() {
        let early = Timestamp { micros: 1_000_000 };
        let late = Timestamp { micros: 1_500_000 };

        assert_eq!(late.since(early), Some(Duration::from_millis(500)));
        assert_eq!(late.since(late), Some(Duration::ZERO));
        assert_eq!(early.since(late), None, "a time from the future");
        assert_eq!(late.since(Timestamp::CLOCK_FAULT), None);
        assert_eq!(Timestamp::CLOCK_FAULT.since(early), None);
    }

    /// Bytes read as hex pairs, and a transfer longer than what is kept
    /// says so.
    #[test]
    fn bytes_read_as_hex_pairs() {
        assert_eq!(bytes_to_hex(&[0x01, 0x02, 0x03], 10), "01 02 03");
        assert_eq!(
            bytes_to_hex(&[0x01, 0x02, 0x03, 0x04, 0x05], 3),
            "01 02 03..."
        );
        assert_eq!(bytes_to_hex(&[], 8), "", "nothing reads as nothing");
    }

    /// A sample reads as a time and the head of what moved.
    ///
    /// Both programs' panels show it this way: the one at the spacecraft's
    /// end of a link and the one at the device's end are read side by side,
    /// so a byte that read differently in the two would look like a
    /// difference in the data.
    #[test]
    fn a_sample_reads_as_a_time_and_the_head_of_the_transfer() {
        // Nothing recorded: the placeholder, and no bytes. A direction that
        // has carried nothing is not a direction that carried no bytes.
        let (time, data) = DHSample::new().panel_lines();
        assert_eq!(time, NO_TRANSFER_TIME);
        assert_eq!(data, "");

        let mut sample = DHSample::new();
        sample.record(&[0x52, 0x45, 0x41, 0x44, 0x0D]);
        sample.time = Some(Timestamp {
            micros: 3_661_000_000,
        });
        assert_eq!(
            sample.panel_lines(),
            ("01:01:01".to_string(), "52 45 41 44 0D".to_string())
        );

        // And a transfer longer than the sample keeps shows a head and says
        // so: without the ellipsis a packet of twelve bytes and one of eight
        // read alike.
        let mut sample = DHSample::new();
        sample.record(&[0xAB; 12]);
        sample.time = Some(Timestamp { micros: 0 });
        let (_, data) = sample.panel_lines();
        assert_eq!(data, "AB AB AB AB AB AB AB AB...");
    }

    /// A sample of a value reads as the temperature it is.
    ///
    /// What the ground shows for a reading, where it showed four bytes of
    /// hexadecimal. Asked of the configuration and not of the data: the same
    /// four bytes are shown as bytes for a node that does not send values,
    /// because every four bytes are a value and a guess from the width would
    /// show a four-character decision as a temperature.
    #[test]
    fn a_sample_of_a_value_reads_as_a_temperature() {
        use crate::node::vehicle::compute::as_value;

        let at = |sample: &mut DHSample| {
            sample.time = Some(Timestamp {
                micros: 3_661_000_000,
            })
        };

        let mut sample = DHSample::new();
        sample.record(
            &as_value(293.15, crate::unit::Unit::Kelvin)
                .expect("a temperature"),
        );
        at(&mut sample);
        assert_eq!(
            sample.panel_lines_of(Some(crate::unit::Unit::Kelvin)),
            ("01:01:01".to_string(), "293.15 K".to_string())
        );
        // The same sample from a node that sends something else: the bytes.
        assert_eq!(
            sample.panel_lines_of(None),
            ("01:01:01".to_string(), "11 79 1D 30".to_string())
        );

        // Below zero, which is what the sign on a value is for: a conversion
        // with the wrong offset reads as what it is and not as 4295 K.
        let mut sample = DHSample::new();
        sample.record(
            &as_value(-40.0, crate::unit::Unit::Kelvin).expect("below zero"),
        );
        at(&mut sample);
        assert_eq!(
            sample.panel_lines_of(Some(crate::unit::Unit::Kelvin)).1,
            "-40 K"
        );

        // A node that sends values and sent something that is not one: the
        // bytes, because that is what says something is wrong with it.
        let mut sample = DHSample::new();
        sample.record(b"293.15");
        at(&mut sample);
        assert_eq!(
            sample.panel_lines_of(Some(crate::unit::Unit::Kelvin)).1,
            "32 39 33 2E 31 35"
        );

        // And a direction that has carried nothing is still the placeholder,
        // whichever kind of node it is.
        assert_eq!(
            DHSample::new().panel_lines_of(Some(crate::unit::Unit::Kelvin)),
            (NO_TRANSFER_TIME.to_string(), String::new())
        );
    }

    /// A timestamp reads as the time of day it names.
    ///
    /// Including the part that matters and is easiest to leave out: a real
    /// timestamp is tens of thousands of days past the epoch, so the day has
    /// to be taken off it. A panel showing 472222:13:20 would be a panel
    /// showing the epoch.
    #[test]
    fn a_timestamp_reads_as_a_time_of_day() {
        // A time is microseconds since the epoch, so a test that means a
        // second says so.
        let at = |seconds: u64| {
            Timestamp {
                micros: seconds * 1_000_000,
            }
            .time_of_day()
        };

        assert_eq!(at(0), "00:00:00");
        assert_eq!(at(3661), "01:01:01");
        assert_eq!(at(86_399), "23:59:59", "the last second of a day");
        assert_eq!(at(86_400), "00:00:00", "and the first of the next");
        assert_eq!(
            at(1_700_000_000),
            "22:13:20",
            "a timestamp of the kind a clock actually gives"
        );

        // The fractions of a second are not shown, so two times within one
        // second read alike: a panel refreshed twice a second cannot show
        // them, and a time whose last digits changed between two looks would
        // read as traffic that had not happened.
        assert_eq!(
            Timestamp {
                micros: 1_700_000_000_999_999,
            }
            .time_of_day(),
            at(1_700_000_000)
        );
    }

    #[test]
    fn a_sample_records_the_head_of_a_transfer() {
        let mut sample = DHSample::new();
        assert!(sample.is_empty(), "nothing has moved yet");
        assert_eq!(sample.data(), &[] as &[u8]);

        sample.record(&[1, 2, 3]);
        assert!(!sample.is_empty());
        assert_eq!(sample.data(), &[1, 2, 3]);
        assert_eq!(sample.total, 3);
        assert!(!sample.was_truncated());
        assert!(sample.time.is_some(), "a recorded transfer has a time");
    }

    #[test]
    fn a_sample_keeps_only_what_fits() {
        // A packet may be any size; a sample is one fixed-size value, so the
        // head is kept and the rest dropped.
        let long: Vec<u8> = (0..64).collect();
        let mut sample = DHSample::new();
        sample.record(&long);

        assert_eq!(sample.data().len(), DH_SAMPLE_BYTES);
        assert_eq!(sample.data(), &long[..DH_SAMPLE_BYTES]);
        // The whole length survives, so a display can say there was more.
        assert_eq!(sample.total, 64);
        assert!(sample.was_truncated());
    }

    #[test]
    fn recording_again_replaces_the_previous_sample() {
        // Including the bytes the shorter transfer does not reach, or a long
        // transfer followed by a short one would show the tail of the first.
        let mut sample = DHSample::new();
        sample.record(&[9; DH_SAMPLE_BYTES]);
        sample.record(&[1, 2]);

        assert_eq!(sample.data(), &[1, 2]);
        assert_eq!(sample.bytes[2..], [0; DH_SAMPLE_BYTES - 2]);
        assert_eq!(sample.total, 2);
        assert!(!sample.was_truncated());
    }

    #[test]
    fn a_zero_length_transfer_is_still_a_transfer() {
        // It has a time, so a panel shows when rather than the placeholder.
        let mut sample = DHSample::new();
        sample.record(&[]);

        assert!(!sample.is_empty());
        assert_eq!(sample.data(), &[] as &[u8]);
    }

    /// The four SPI modes carry the clock polarity and phase their numbers
    /// mean.
    #[test]
    fn spi_modes_carry_the_polarity_and_phase_their_numbers_mean() {
        for (mode, cpol, cpha) in [
            (crate::SpiMode::Mode0, false, false),
            (crate::SpiMode::Mode1, false, true),
            (crate::SpiMode::Mode2, true, false),
            (crate::SpiMode::Mode3, true, true),
        ] {
            assert_eq!(mode.cpol(), cpol, "cpol of mode {mode}");
            assert_eq!(mode.cpha(), cpha, "cpha of mode {mode}");
        }
    }
}
