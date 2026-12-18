//! The beacon, as it goes on the link.
//!
//! What tcspecial sends every `beacon.default_interval`, whether or not
//! anything has connected to it: the build it is, the digest of the
//! configuration it read, the beacon's own number, whether this start has
//! yet been matched by the ground, whether it found test code in this run
//! or this build, whether its memory is locked into RAM, whether the ground
//! should ask its status, the digest of what it worked out of its
//! configuration, and which interface it speaks. A ground
//! station that is only listening can then see which software is flying,
//! which device set it is serving and whether it has just come back, rather
//! than having to ask before it can know.
//!
//! A beacon is text, and nothing but text: its fields in order, a colon
//! between each, so that a person reading a packet capture or a log reads it
//! as it is, with no decoder. Numbers are decimal and digests hexadecimal:
//!
//! ```text
//! tcspecial:1.2.3:e3b0c442...7852b855:42:normal:flight:locked:status-ok:89ab...4567:0123...cdef
//! ```
//!
//! which is the name, the version, the configuration's digest, the beacon's
//! number, `restart` or `normal` for the restart flag, `flight` or `test` for
//! the flight check (see [`FlightCheck`]), `locked` or `unlocked` for the
//! memory flag, `status-ok` or `ask-status` for the status flag, the link
//! digest (see [`crate::graph::link_table`]) and the interface's digest. It
//! is read strictly: anything else at the beacon port, or a field out of
//! its form, is not a beacon. A beacon carries no
//! check of its own: the transport under it checks it, as UDP's checksum
//! does here.
//!
//! Its layout -- ten text fields, each but the last ended by a colon, the
//! last 32 characters that end the datagram -- is stated in XTCE in
//! `xtce/beacon.xtce`, which changes only deliberately, and packed and unpacked by the code
//! tcs-xtce generates from it, which allocates nothing. What the text must say
//! -- the name, digits only, lower-case hex -- and turning it into numbers and
//! digests and back, is here, and in `python/tcsprotocol/beacon.py` over
//! the Python tcs-xtce generates from the same document; the two are held to
//! each other by the same examples in their tests.

use std::fmt;
use std::fmt::Write as _;

use tcsxtce::packet::{Codec, FixedString, Packet, PacketError};

use crate::beacon_packet as packet;

use crate::config_digest::{
    bytes_of_hex, ConfigDigest, ConfigVersion, DIGEST_BYTES,
};
use crate::graph::link_table::LinkDigest;
use crate::interface::{InterfaceDigest, INTERFACE_DIGEST_BYTES};

/// The name every beacon starts with.
pub const BEACON_NAME: &str = "tcspecial";

/// What the restart flag's field says when the flag is set: this start has
/// not yet been matched, or has taken a RESTART.
pub const RESTART_FLAG: &str = "restart";
/// What it says when none is.
pub const NORMAL_FLAG: &str = "normal";

/// What the flight check's field says of a run with no test code in it.
pub const FLIGHT_CHECK: &str = "flight";
/// What it says of a run that has test code in it, or might.
pub const TEST_CHECK: &str = "test";

/// What the memory flag's field says where the vehicle's memory is locked
/// into RAM.
pub const LOCKED_FLAG: &str = "locked";
/// What it says where it is not: the lock failed, or was not asked for,
/// and the vehicle runs without it.
pub const UNLOCKED_FLAG: &str = "unlocked";

/// What the status flag's field says where nothing QUERY_STATUS answers
/// for is wrong.
pub const STATUS_OK_FLAG: &str = "status-ok";
/// What it says where something is: the ground should send QUERY_STATUS.
pub const ASK_STATUS_FLAG: &str = "ask-status";

/// What tcspecial found when it checked, before its first beacon, whether
/// test code is in this run.
///
/// Said in every beacon, and not once, because any one packet can be lost:
/// a ground station that heard none of the first beacons still hears this in
/// the next. Every check is made before the first beacon goes, so a beacon
/// that says this says it of checks that are finished. See "Test Code Never
/// Flies" in `docs/tcspecial-design.rst`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightCheck {
    /// Flight code and nothing else: a run under `simulate: none`, from a
    /// build with no feature that never flies.
    Flight,
    /// Test code is in this run or in this build, or the sender has not
    /// said: a run under `simulate: some` or `all`, or a build with a
    /// feature that never flies, whether or not it is in use.
    Test,
}

impl FlightCheck {
    /// Names the check as the beacon writes it.
    ///
    /// # Returns
    ///
    /// [`FLIGHT_CHECK`] or [`TEST_CHECK`].
    pub fn name(self) -> &'static str {
        match self {
            FlightCheck::Flight => FLIGHT_CHECK,
            FlightCheck::Test => TEST_CHECK,
        }
    }
}

impl fmt::Display for FlightCheck {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The longest a beacon is: the name, a version of three parts of up to
/// three digits, the configuration's digest, a number of up to ten digits,
/// the longer restart flag, the longer flight check, the longer memory flag,
/// the longer status flag, the link digest and the interface's digest, with
/// the nine colons between them: 230 bytes. Each digest is two hex digits a
/// byte, sixty-four for a configuration's or a link digest, a SHA-256, and
/// thirty-two for the interface's, which is tcs-xtce's.
pub const BEACON_BYTES: usize = 9
    + 11
    + 2 * DIGEST_BYTES
    + 10
    + 7
    + 6
    + 8
    + 10
    + 2 * DIGEST_BYTES
    + 2 * INTERFACE_DIGEST_BYTES
    + 9;

/// What a beacon says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Beacon {
    /// Which beacon this is, counted by the tcspecial that sent it from one.
    ///
    /// A beacon answers no command, so the number is the beacon's own: a
    /// ground station that sees 7 after 5 knows it missed one rather than
    /// wondering whether the spacecraft went quiet. Counted by the sender, so
    /// it starts again at one when tcspecial does; a number going backwards
    /// is therefore a restart, which is worth knowing and is not the same
    /// thing as a gap.
    pub sequence: u32,
    /// The version of the build that sent it, from its `Cargo.toml`.
    pub version: ConfigVersion,
    /// The digest of the configuration file the sender read, which is what
    /// says which device set it is serving: a configuration states no version
    /// of its own.
    pub digest: ConfigDigest,
    /// The restart flag: set at every start of tcspecial -- the first, a
    /// commanded restart, a crash the supervisor restarted, a power cycle --
    /// and from the moment a RESTART is taken, and clear only once the start
    /// has taken a CONNECT whose configuration checksum is the one it runs.
    /// While it is set the vehicle sends the ground nothing but beacons and
    /// answers, and acts on no command but CONNECT, RESTART_ARM and RESTART.
    /// See "Configurations named by their checksum" in
    /// `docs/tcspecial-design.rst`.
    pub restart_flag: bool,
    /// Whether the sender found test code in its run or its build, checked
    /// before its first beacon: see [`FlightCheck`].
    pub flight_check: FlightCheck,
    /// Whether the sender's memory is locked into RAM. A vehicle whose lock
    /// failed runs without it rather than not at all, and says so here, in
    /// every beacon, because any one can be lost: see "Locking memory" in
    /// `docs/tcspecial.rst`.
    pub memory_locked: bool,
    /// Whether the ground should send QUERY_STATUS: set while anything it
    /// answers for is wrong. See [`crate::status`].
    pub ask_status: bool,
    /// The digest of what the sender worked out of its configuration: its
    /// ports, APIDs and message IDs, and how it lays out consolidations. See
    /// [`crate::graph::link_table`]. A ground station that worked out
    /// another reads the same file otherwise than the vehicle.
    pub links: LinkDigest,
    /// The interface the sender speaks: the digest of the XTCE documents it
    /// was built from. See [`crate::interface`].
    pub interface: InterfaceDigest,
}

impl Beacon {
    /// Makes a beacon with its restart flag clear, its flight check
    /// [`FlightCheck::Test`] and its memory unlocked, which claim nothing,
    /// asking no status, speaking the interface this build was generated
    /// from.
    ///
    /// # Arguments
    ///
    /// * `sequence` - Which beacon this is, counted from one.
    /// * `version`  - The version of the build that sends it.
    /// * `digest`   - The digest of the configuration the sender read.
    /// * `links`    - The digest of what it worked out of it.
    ///
    /// # Returns
    ///
    /// The beacon, with `restart_flag` clear, `flight_check` `Test`,
    /// `memory_locked` and `ask_status` false.
    pub fn new(
        sequence: u32,
        version: ConfigVersion,
        digest: ConfigDigest,
        links: LinkDigest,
    ) -> Self {
        Self {
            sequence,
            version,
            digest,
            restart_flag: false,
            flight_check: FlightCheck::Test,
            memory_locked: false,
            ask_status: false,
            links,
            interface: InterfaceDigest::of_this_build(),
        }
    }

    /// Says whether the restart flag is set.
    ///
    /// # Arguments
    ///
    /// * `restart_flag` - Whether this start has not yet taken a matching
    ///                    CONNECT, or has taken a RESTART.
    ///
    /// # Returns
    ///
    /// This beacon, with `restart_flag` set to the value given.
    pub fn restart_flag(self, restart_flag: bool) -> Self {
        Self {
            restart_flag,
            ..self
        }
    }

    /// Says what the sender's flight check found.
    ///
    /// # Arguments
    ///
    /// * `flight_check` - Whether test code is in the run or the build.
    ///
    /// # Returns
    ///
    /// This beacon, with `flight_check` set to the value given.
    pub fn flight_check(self, flight_check: FlightCheck) -> Self {
        Self {
            flight_check,
            ..self
        }
    }

    /// Says whether the sender's memory is locked into RAM.
    ///
    /// # Arguments
    ///
    /// * `memory_locked` - Whether it is.
    ///
    /// # Returns
    ///
    /// This beacon, with `memory_locked` set to the value given.
    pub fn memory_locked(self, memory_locked: bool) -> Self {
        Self {
            memory_locked,
            ..self
        }
    }

    /// Says whether the ground should send QUERY_STATUS.
    ///
    /// # Arguments
    ///
    /// * `ask_status` - Whether anything QUERY_STATUS answers for is wrong.
    ///
    /// # Returns
    ///
    /// This beacon, with `ask_status` set to the value given.
    pub fn ask_status(self, ask_status: bool) -> Self {
        Self { ask_status, ..self }
    }

    /// Reads the beacon a datagram holds.
    ///
    /// A datagram must be a beacon and nothing else, field for field: one
    /// that is longer, is not text, has another number of fields or a
    /// field out of its form is refused rather than read as far as it goes,
    /// so that something else sending to the beacon port is seen for what
    /// it is. Allocates nothing.
    ///
    /// # Arguments
    ///
    /// * `datagram` - The datagram received on the beacon port.
    ///
    /// # Returns
    ///
    /// The beacon it holds.
    ///
    /// # Errors
    ///
    /// [`BeaconError::Length`] if the datagram is longer than
    /// [`BEACON_BYTES`], and [`BeaconError::Field`] if it is not text or a
    /// field is not what a beacon says.
    pub fn read(datagram: &[u8]) -> Result<Beacon, BeaconError> {
        if datagram.len() > BEACON_BYTES {
            return Err(BeaconError::Length(datagram.len()));
        }
        if datagram.is_empty() {
            return Err(BeaconError::Field("it is empty"));
        }
        if std::str::from_utf8(datagram).is_err() {
            return Err(BeaconError::Field("it is not text"));
        }
        let (fields, used) = packet::Beacon::decode_prefix(datagram)
            .map_err(|why| BeaconError::Field(missing(&why)))?;
        if used != datagram.len() {
            return Err(BeaconError::Field("it has more than ten fields"));
        }

        if fields.beacon_name.as_str() != BEACON_NAME {
            return Err(BeaconError::Field("it does not start \"tcspecial:\""));
        }
        let version = version_of(&fields.beacon_version)
            .ok_or(BeaconError::Field("the version is not three numbers"))?;
        let digest = bytes_of_hex(&fields.beacon_digest).ok_or(
            BeaconError::Field("the configuration digest is not 64 hex digits"),
        )?;
        let sequence = decimal_of(&fields.beacon_number)
            .ok_or(BeaconError::Field("the number is not a number"))?;
        let restart_flag =
            match fields.beacon_flag.as_str() {
                RESTART_FLAG => true,
                NORMAL_FLAG => false,
                _ => return Err(BeaconError::Field(
                    "the restart flag is neither \"restart\" nor \"normal\"",
                )),
            };
        let flight_check = match fields.beacon_checks.as_str() {
            FLIGHT_CHECK => FlightCheck::Flight,
            TEST_CHECK => FlightCheck::Test,
            _ => {
                return Err(BeaconError::Field(
                    "the flight check is neither \"flight\" nor \"test\"",
                ))
            }
        };
        let memory_locked =
            match fields.beacon_memory.as_str() {
                LOCKED_FLAG => true,
                UNLOCKED_FLAG => false,
                _ => return Err(BeaconError::Field(
                    "the memory flag is neither \"locked\" nor \"unlocked\"",
                )),
            };
        let ask_status = match fields.beacon_status.as_str() {
            ASK_STATUS_FLAG => true,
            STATUS_OK_FLAG => false,
            _ => {
                return Err(BeaconError::Field(
                    "the status flag is neither \"status-ok\" nor \
                     \"ask-status\"",
                ))
            }
        };
        let links = bytes_of_hex(&fields.beacon_links).ok_or(
            BeaconError::Field("the link digest is not 64 hex digits"),
        )?;
        let interface = bytes_of_hex(&fields.beacon_interface).ok_or(
            BeaconError::Field("the interface digest is not 32 hex digits"),
        )?;
        Ok(Beacon {
            sequence,
            version,
            digest: ConfigDigest(digest),
            restart_flag,
            flight_check,
            memory_locked,
            ask_status,
            links: LinkDigest(links),
            interface: InterfaceDigest(interface),
        })
    }

    /// This beacon as it goes on the link, in a vector of its own.
    ///
    /// For a beacon sent once, as a test sends one. Something that sends a
    /// beacon every interval packs it with a [`BeaconPacker`], which allocates
    /// nothing after it is made.
    pub fn to_bytes(&self) -> Vec<u8> {
        BeaconPacker::new().pack(self).to_vec()
    }
}

/// Says what a beacon that the generated code could not read is missing,
/// in the words a beacon's refusal uses: a field that does not end in its
/// colon, or runs past its room, is the next field missing or the field
/// itself out of its form.
///
/// # Arguments
///
/// * `why` - What the generated code refused, naming the field.
///
/// # Returns
///
/// The first thing wrong, as [`BeaconError::Field`] says it.
fn missing(why: &PacketError) -> &'static str {
    let (field, too_long) = match why {
        PacketError::TooLong { field } => (*field, true),
        PacketError::Truncated { field } => (*field, false),
        PacketError::InvalidString { .. } => return "it is not text",
        _ => ("", false),
    };
    match (field, too_long) {
        ("BeaconName", _) => "it does not start \"tcspecial:\"",
        ("BeaconVersion", true) => "the version is not three numbers",
        ("BeaconVersion", false) => "it has no configuration digest",
        ("BeaconDigest", true) => {
            "the configuration digest is not 64 hex digits"
        }
        ("BeaconDigest", false) => "it has no number",
        ("BeaconNumber", true) => "the number is not a number",
        ("BeaconNumber", false) => "it has no restart flag",
        ("BeaconFlag", true) => {
            "the restart flag is neither \"restart\" nor \"normal\""
        }
        ("BeaconFlag", false) => "it has no flight check",
        ("BeaconChecks", true) => {
            "the flight check is neither \"flight\" nor \"test\""
        }
        ("BeaconChecks", false) => "it has no memory flag",
        ("BeaconMemory", true) => {
            "the memory flag is neither \"locked\" nor \"unlocked\""
        }
        ("BeaconMemory", false) => "it has no status flag",
        ("BeaconStatus", true) => {
            "the status flag is neither \"status-ok\" nor \"ask-status\""
        }
        ("BeaconStatus", false) => "it has no link digest",
        ("BeaconLinks", true) => "the link digest is not 64 hex digits",
        ("BeaconLinks", false) => "it has no interface digest",
        _ => "the interface digest is not 32 hex digits",
    }
}

/// Reads a version written `major.minor.patch`, each part decimal digits
/// that fit a byte, and nothing else.
///
/// # Arguments
///
/// * `text` - The version.
///
/// # Returns
///
/// The version, or `None` where the text is not one.
fn version_of(text: &str) -> Option<ConfigVersion> {
    let mut parts = text.split('.');
    let mut part = || -> Option<u8> {
        let digits = parts.next()?;
        u8::try_from(decimal_of(digits)?).ok()
    };
    let version = ConfigVersion {
        major: part()?,
        minor: part()?,
        patch: part()?,
    };
    parts.next().is_none().then_some(version)
}

/// Reads a number written in decimal digits, and nothing else -- no sign, no
/// space -- that fits 32 bits.
///
/// # Arguments
///
/// * `text` - The digits.
///
/// # Returns
///
/// The number, or `None` where the text is not that.
fn decimal_of(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Packs beacons into a buffer it keeps, for a loop that sends them.
///
/// The buffer is the generated codec's, made here, once, as long as the
/// longest beacon, and every beacon is written into it in place: each field
/// is formatted into the room the generated packet holds for it, and
/// neither allocates.
pub struct BeaconPacker {
    codec: Codec,
}

impl BeaconPacker {
    /// Makes a packer, with its buffer, ready to pack beacons.
    ///
    /// # Returns
    ///
    /// The packer.
    pub fn new() -> Self {
        Self {
            codec: Codec::for_packet::<packet::Beacon>(),
        }
    }

    /// Writes `beacon`: its text, in the packer's own buffer.
    ///
    /// # Arguments
    ///
    /// * `beacon` - The beacon to write.
    ///
    /// # Returns
    ///
    /// The beacon's text, in the packer's buffer, good until the next call.
    pub fn pack(&mut self, beacon: &Beacon) -> &[u8] {
        // Every field fits: each has the room of the longest it can say, so
        // none of the writes can fail, and `fmt` into a fixed string
        // allocates nothing.
        fn text<const N: usize>(said: impl fmt::Display) -> FixedString<N> {
            let mut out = FixedString::new();
            let _ = write!(out, "{said}");
            out
        }
        let packet = packet::Beacon {
            beacon_name: text(BEACON_NAME),
            beacon_version: text(beacon.version),
            beacon_digest: text(beacon.digest),
            beacon_number: text(beacon.sequence),
            beacon_flag: text(if beacon.restart_flag {
                RESTART_FLAG
            } else {
                NORMAL_FLAG
            }),
            beacon_checks: text(beacon.flight_check),
            beacon_memory: text(if beacon.memory_locked {
                LOCKED_FLAG
            } else {
                UNLOCKED_FLAG
            }),
            beacon_status: text(if beacon.ask_status {
                ASK_STATUS_FLAG
            } else {
                STATUS_OK_FLAG
            }),
            beacon_links: text(beacon.links),
            beacon_interface: text(beacon.interface),
        };
        self.codec
            .encode(&packet)
            .expect("every beacon fits its layout")
    }
}

impl Default for BeaconPacker {
    fn default() -> Self {
        Self::new()
    }
}

/// Why a datagram is not a beacon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeaconError {
    /// It is this long, which is longer than any beacon.
    Length(usize),
    /// It does not say what a beacon says, and this is the first thing
    /// wrong with it.
    Field(&'static str),
}

impl fmt::Display for BeaconError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BeaconError::Length(length) => write!(
                f,
                "{length} bytes, where a beacon is at most {BEACON_BYTES}: \
                 something other than tcspecial, or a tcspecial of another \
                 layout, is sending to the beacon port"
            ),
            BeaconError::Field(why) => write!(
                f,
                "not a beacon ({why}): something other than tcspecial, or a \
                 tcspecial of another layout, is sending to the beacon port"
            ),
        }
    }
}

impl std::error::Error for BeaconError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn version() -> ConfigVersion {
        ConfigVersion::of_text("1.2.3").expect("1.2.3 is a version")
    }

    /// Gives the digest the tests' beacons carry.
    ///
    /// # Returns
    ///
    /// A fixed, recognizable digest.
    fn digest() -> ConfigDigest {
        // The SHA-256 of nothing.
        ConfigDigest::of_hex(
            "e3b0c44298fc1c149afbf4c8996fb924\
             27ae41e4649b934ca495991b7852b855",
        )
        .expect("64 lower-case hex digits")
    }

    /// Gives the link digest the tests' beacons carry.
    ///
    /// # Returns
    ///
    /// A fixed, recognizable digest, unlike the configuration's.
    fn links() -> LinkDigest {
        LinkDigest([0x5a; DIGEST_BYTES])
    }

    /// The link digest's text.
    const LINKS: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a\
                         5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

    /// The fields in order, as text, a colon between each.
    #[test]
    fn a_beacon_is_its_fields_in_order_as_text() {
        let beacon = Beacon::new(0x01020304, version(), digest(), links())
            .restart_flag(true);
        let want = format!(
            "tcspecial:1.2.3:e3b0c44298fc1c149afbf4c8996fb924\
             27ae41e4649b934ca495991b7852b855:16909060:\
             restart:test:unlocked:status-ok:{LINKS}:{}",
            InterfaceDigest::of_this_build()
        );
        assert_eq!(beacon.to_bytes(), want.as_bytes());
        let normal = Beacon::new(7, version(), digest(), links()).to_bytes();
        assert!(
            String::from_utf8(normal)
                .unwrap()
                .contains(":7:normal:test:"),
            "the flag in words"
        );
    }

    /// A beacon claims flight only where its sender said so: `new` makes
    /// one that says `test`, and each reads back as itself.
    #[test]
    fn a_beacon_says_test_unless_its_sender_says_flight() {
        let made = Beacon::new(7, version(), digest(), links());
        assert_eq!(made.flight_check, FlightCheck::Test);
        let flight = made.flight_check(FlightCheck::Flight);
        let text = String::from_utf8(flight.to_bytes()).unwrap();
        assert!(text.contains(":7:normal:flight:"), "{text}");
        assert_eq!(Beacon::read(text.as_bytes()), Ok(flight));
        assert_eq!(Beacon::read(&made.to_bytes()), Ok(made));
    }

    /// The longest beacon there can be fits the packer, exactly.
    #[test]
    fn the_longest_beacon_is_beacon_bytes_long() {
        let longest = Beacon::new(
            u32::MAX,
            ConfigVersion {
                major: 255,
                minor: 255,
                patch: 255,
            },
            digest(),
            links(),
        )
        .restart_flag(true)
        .flight_check(FlightCheck::Flight)
        .ask_status(true);
        let packed = longest.to_bytes();
        assert_eq!(packed.len(), BEACON_BYTES);
        assert_eq!(Beacon::read(&packed), Ok(longest));
        assert_eq!(
            BEACON_BYTES,
            <packet::Beacon as Packet>::MAX_BYTES,
            "the XTCE's longest beacon is the one this says"
        );
    }

    /// The beacon the generated code packs is byte for byte the one the
    /// hand-written packer that came before it wrote, for the same beacons,
    /// with the link digest the beacon has carried since 2026-11-15 before
    /// the interface's, the flight check it has carried since 2026-11-18
    /// after the restart flag, the memory and status flags it has carried
    /// since 2026-12-07 after that, and the configuration's and the link
    /// digests at a SHA-256's sixty-four hex digits since 2026-12-16: these
    /// are what it wrote, with those.
    #[test]
    fn the_beacon_is_what_the_hand_written_packer_wrote() {
        let interface = InterfaceDigest([0xab; INTERFACE_DIGEST_BYTES]);
        for (beacon, written) in [
            (
                Beacon::new(0x01020304, version(), digest(), links())
                    .restart_flag(true),
                "tcspecial:1.2.3:e3b0c44298fc1c149afbf4c8996fb924\
                 27ae41e4649b934ca495991b7852b855:16909060:\
                 restart:test:unlocked:status-ok:\
                 5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a\
                 5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a:\
                 abababababababababababababababab",
            ),
            (
                Beacon::new(
                    1,
                    ConfigVersion::of_text("0.1.0").unwrap(),
                    digest(),
                    links(),
                )
                .flight_check(FlightCheck::Flight)
                .memory_locked(true),
                "tcspecial:0.1.0:e3b0c44298fc1c149afbf4c8996fb924\
                 27ae41e4649b934ca495991b7852b855:1:normal:\
                 flight:locked:status-ok:5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a\
                 5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a:\
                 abababababababababababababababab",
            ),
            (
                Beacon::new(
                    u32::MAX,
                    ConfigVersion {
                        major: 255,
                        minor: 255,
                        patch: 255,
                    },
                    ConfigDigest([0; DIGEST_BYTES]),
                    LinkDigest([0xff; DIGEST_BYTES]),
                )
                .restart_flag(true)
                .ask_status(true),
                "tcspecial:255.255.255:00000000000000000000000000000000\
                 00000000000000000000000000000000:\
                 4294967295:restart:test:unlocked:ask-status:\
                 ffffffffffffffffffffffffffffffff\
                 ffffffffffffffffffffffffffffffff:\
                 abababababababababababababababab",
            ),
        ] {
            let beacon = Beacon {
                interface,
                ..beacon
            };
            assert_eq!(
                String::from_utf8(beacon.to_bytes()).unwrap(),
                written,
                "{beacon:?}"
            );
            assert_eq!(Beacon::read(written.as_bytes()), Ok(beacon));
        }
    }

    #[test]
    fn a_beacon_reads_back_as_itself() {
        let beacon = Beacon::new(7, version(), digest(), links());
        assert_eq!(Beacon::read(&beacon.to_bytes()), Ok(beacon));
        let flagged = beacon.restart_flag(true);
        assert_eq!(Beacon::read(&flagged.to_bytes()), Ok(flagged));
        let locked = beacon.memory_locked(true).ask_status(true);
        assert_eq!(Beacon::read(&locked.to_bytes()), Ok(locked));
    }

    #[test]
    fn one_packer_packs_beacon_after_beacon_in_the_one_buffer() {
        let mut packer = BeaconPacker::new();
        let first = packer
            .pack(&Beacon::new(1, version(), digest(), links()))
            .as_ptr();
        let other = Beacon::new(
            2,
            ConfigVersion::of_this_build(),
            ConfigDigest([9; DIGEST_BYTES]),
            LinkDigest([8; DIGEST_BYTES]),
        );
        let second = packer.pack(&other);
        assert_eq!(second.as_ptr(), first);
        assert_eq!(Beacon::read(second), Ok(other));
    }

    /// A datagram is a beacon only where every field is in its form: what
    /// is read is what was written, and nothing is guessed at.
    #[test]
    fn a_field_out_of_its_form_is_not_a_beacon() {
        let good = String::from_utf8(
            Beacon::new(1, version(), digest(), links()).to_bytes(),
        )
        .unwrap();
        assert!(Beacon::read(good.as_bytes()).is_ok());
        let interface = InterfaceDigest::of_this_build().to_string();
        let sha256 = digest().to_string();
        let upper = sha256.to_uppercase();
        let l = LINKS;
        let f = "flight";
        let m = "locked:status-ok";
        // Everything before the memory flag, as it is in a beacon.
        let h = format!("tcspecial:1.2.3:{sha256}:1:normal:{f}");
        for bad in [
            format!(
                "Tcspecial:1.2.3:{sha256}:1:normal:{f}:{m}:{l}:{interface}"
            ),
            format!("tcspecial:1.2:{sha256}:1:normal:{f}:{m}:{l}:{interface}"),
            format!(
                "tcspecial:1.2.256:{sha256}:1:normal:{f}:{m}:{l}:{interface}"
            ),
            format!(
                "tcspecial:1.2.3:{}:1:normal:{f}:{m}:{l}:{interface}",
                &sha256[1..]
            ),
            format!("tcspecial:1.2.3:{upper}:1:normal:{f}:{m}:{l}:{interface}"),
            format!(
                "tcspecial:1.2.3:{sha256}:+1:normal:{f}:{m}:{l}:{interface}"
            ),
            format!(
                "tcspecial:1.2.3:{sha256}: 1:normal:{f}:{m}:{l}:{interface}"
            ),
            format!(
                "tcspecial:1.2.3:{sha256}:4294967296:normal:{f}:{m}:{l}:\
                 {interface}"
            ),
            format!("tcspecial:1.2.3:{sha256}:1:yes:{f}:{m}:{l}:{interface}"),
            format!(
                "tcspecial:1.2.3:{sha256}:1:normal:Flight:{m}:{l}:{interface}"
            ),
            format!(
                "tcspecial:1.2.3:{sha256}:1:normal:tests:{m}:{l}:{interface}"
            ),
            format!("tcspecial:1.2.3:{sha256}:1:normal::{m}:{l}:{interface}"),
            format!(
                "tcspecial:1.2.3:{sha256}:1:normal:{f}:{m}:{}:{interface}",
                &l[1..]
            ),
            format!("{h}:{m}:{upper}:{interface}"),
            // The memory flag and the status flag out of their forms.
            format!("{h}:Locked:status-ok:{l}:{interface}"),
            format!("{h}:locked:ok:{l}:{interface}"),
            format!("{h}:status-ok:locked:{l}:{interface}"),
            format!("{h}::status-ok:{l}:{interface}"),
            // A beacon of the eight fields before the memory and status
            // flags, of the seven before the flight check, and of the six
            // before the link digest.
            format!("{h}:{l}:{interface}"),
            format!("tcspecial:1.2.3:{sha256}:1:normal:{l}:{interface}"),
            format!("tcspecial:1.2.3:{sha256}:1:normal:{interface}"),
            format!("{h}:{m}:{l}"),
            format!("{h}:{m}:{l}:{interface}:"),
            format!("{good}\n"),
        ] {
            assert!(
                matches!(
                    Beacon::read(bad.as_bytes()),
                    Err(BeaconError::Field(_))
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_datagram_longer_than_a_beacon_or_not_text_is_not_one() {
        let long = vec![b'a'; BEACON_BYTES + 1];
        assert_eq!(
            Beacon::read(&long),
            Err(BeaconError::Length(BEACON_BYTES + 1))
        );
        assert!(matches!(
            Beacon::read(b"tcspecial:\xff"),
            Err(BeaconError::Field(_))
        ));
        assert!(matches!(Beacon::read(b""), Err(BeaconError::Field(_))));
    }
}
