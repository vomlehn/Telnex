//! A GATT client: one characteristic's value on a Bluetooth Low Energy
//! sensor, read, notified and written over the attribute protocol (ATT).
//!
//! The protocol is the Bluetooth Core Specification's, Volume 3: ATT in
//! Part F, GATT's procedures over it in Part G. It runs over any socket
//! that keeps each packet whole -- an L2CAP socket on the attribute
//! channel to a sensor (see [`crate::linux::bluetooth`]), or one end of a
//! Unix `SOCK_SEQPACKET` pair in a test -- so that what is here is tested
//! without a radio.
//!
//! Opening finds the characteristic: the primary service by its UUID
//! (GATT's "Discover Primary Service by Service UUID"), the
//! characteristic in it by its UUID ("Discover All Characteristics of a
//! Service"), and, where it is to notify, its Client Characteristic
//! Configuration descriptor, which is written to turn notifications on.
//! GATT lets a sensor have two services with one UUID, and a service two
//! characteristics with one: the UUIDs then name more than one value, and
//! [`Duplicates`] says what is done.
//!
//! Once open, ATT allows one request outstanding at a time in each
//! direction, so every exchange is made holding one lock. A read is one
//! Read Request and as many Read Blob Requests as a long value needs; a
//! write is one Write Request, whose response is taken later, by the next
//! read or write: one made while the last is unanswered is not sent.
//! Nothing here allocates once it is open.
//!
//! Every request the sensor makes of tcspecial is answered, as ATT
//! requires of a server, with an error: tcspecial has no attributes of its
//! own to give it. An indication is confirmed.

use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

use crate::linux::wait::{wait, Ready, Source, Watch};

/// The ATT MTU tcspecial offers, the most ATT allows: a value of the most
/// a characteristic may hold, 512 bytes, then fits a Read Response's
/// whole, with no Read Blob.
pub const MTU_OFFERED: u16 = 517;

/// The ATT MTU every connection has before it is exchanged, and the least
/// one may be.
pub const MTU_LEAST: u16 = 23;

/// The most a characteristic's value may be, in bytes (Core Specification
/// Vol 3 Part F 3.2.9).
pub const MOST_VALUE: usize = 512;

/// How long a request is waited for before the exchange is given up: ATT's
/// transaction timeout (Vol 3 Part F 3.3.3), after which the connection
/// may carry nothing more.
pub const TRANSACTION: Duration = Duration::from_secs(30);

/// The largest packet that may arrive: the MTU offered.
const MOST_PACKET: usize = MTU_OFFERED as usize;

/// The attribute protocol's operation codes this client uses or answers,
/// from Vol 3 Part F 3.4.8.
mod op {
    /// An Error Response.
    pub const ERROR: u8 = 0x01;
    /// An Exchange MTU Request.
    pub const MTU_REQ: u8 = 0x02;
    /// An Exchange MTU Response.
    pub const MTU_RSP: u8 = 0x03;
    /// A Find Information Request.
    pub const FIND_INFO_REQ: u8 = 0x04;
    /// A Find Information Response.
    pub const FIND_INFO_RSP: u8 = 0x05;
    /// A Find By Type Value Request.
    pub const FIND_BY_TYPE_REQ: u8 = 0x06;
    /// A Find By Type Value Response.
    pub const FIND_BY_TYPE_RSP: u8 = 0x07;
    /// A Read By Type Request.
    pub const READ_BY_TYPE_REQ: u8 = 0x08;
    /// A Read By Type Response.
    pub const READ_BY_TYPE_RSP: u8 = 0x09;
    /// A Read Request.
    pub const READ_REQ: u8 = 0x0a;
    /// A Read Response.
    pub const READ_RSP: u8 = 0x0b;
    /// A Read Blob Request.
    pub const READ_BLOB_REQ: u8 = 0x0c;
    /// A Read Blob Response.
    pub const READ_BLOB_RSP: u8 = 0x0d;
    /// A Read Multiple Request.
    pub const READ_MULTIPLE_REQ: u8 = 0x0e;
    /// A Read By Group Type Request.
    pub const READ_BY_GROUP_REQ: u8 = 0x10;
    /// A Write Request.
    pub const WRITE_REQ: u8 = 0x12;
    /// A Write Response.
    pub const WRITE_RSP: u8 = 0x13;
    /// A Prepare Write Request.
    pub const PREPARE_WRITE_REQ: u8 = 0x16;
    /// An Execute Write Request.
    pub const EXECUTE_WRITE_REQ: u8 = 0x18;
    /// A Handle Value Notification.
    pub const NOTIFICATION: u8 = 0x1b;
    /// A Handle Value Indication.
    pub const INDICATION: u8 = 0x1d;
    /// A Handle Value Confirmation.
    pub const CONFIRMATION: u8 = 0x1e;
    /// A Read Multiple Variable Request.
    pub const READ_MULTIPLE_VARIABLE_REQ: u8 = 0x20;
}

/// The ATT error codes this client gives or names, from Vol 3 Part F
/// 3.4.1.1.
pub mod code {
    /// The handle named is not one the server has.
    pub const INVALID_HANDLE: u8 = 0x01;
    /// The value cannot be read.
    pub const READ_NOT_PERMITTED: u8 = 0x02;
    /// The value cannot be written.
    pub const WRITE_NOT_PERMITTED: u8 = 0x03;
    /// The request is badly formed.
    pub const INVALID_PDU: u8 = 0x04;
    /// The link must be authenticated first: paired.
    pub const INSUFFICIENT_AUTHENTICATION: u8 = 0x05;
    /// The server does not take this request.
    pub const REQUEST_NOT_SUPPORTED: u8 = 0x06;
    /// The offset is past the value's end.
    pub const INVALID_OFFSET: u8 = 0x07;
    /// The client must be authorized first.
    pub const INSUFFICIENT_AUTHORIZATION: u8 = 0x08;
    /// No attribute lies in the range of handles asked about.
    pub const ATTRIBUTE_NOT_FOUND: u8 = 0x0a;
    /// The value is too long to read with a Read Blob.
    pub const ATTRIBUTE_NOT_LONG: u8 = 0x0b;
    /// The link's encryption key is too short.
    pub const INSUFFICIENT_KEY_SIZE: u8 = 0x0c;
    /// The value written is not as long as the attribute takes.
    pub const INVALID_LENGTH: u8 = 0x0d;
    /// The link must be encrypted first: paired.
    pub const INSUFFICIENT_ENCRYPTION: u8 = 0x0f;
}

/// The UUIDs GATT names its own declarations by, from the Bluetooth
/// Assigned Numbers.
mod declaration {
    /// A primary service's declaration.
    pub const PRIMARY_SERVICE: u16 = 0x2800;
    /// A characteristic's declaration.
    pub const CHARACTERISTIC: u16 = 0x2803;
    /// The Client Characteristic Configuration descriptor.
    pub const CLIENT_CONFIGURATION: u16 = 0x2902;
}

/// A characteristic's properties, the bits its declaration gives (Vol 3
/// Part G 3.3.1.1).
pub mod property {
    /// Its value may be read.
    pub const READ: u8 = 0x02;
    /// Its value may be written with a Write Request.
    pub const WRITE: u8 = 0x08;
    /// It may notify its value.
    pub const NOTIFY: u8 = 0x10;
}

/// The Bluetooth Base UUID, 00000000-0000-1000-8000-00805F9B34FB, written
/// most significant byte first: a 16-bit UUID is this with its bytes in
/// the third and fourth places.
const BASE: [u8; 16] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80,
    0x5f, 0x9b, 0x34, 0xfb,
];

/// A UUID, written most significant byte first, as its text gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uuid(pub [u8; 16]);

impl Uuid {
    /// The UUID a 16-bit one stands for.
    ///
    /// # Arguments
    ///
    /// * `short` - The 16-bit UUID.
    ///
    /// # Returns
    ///
    /// It on the Base UUID.
    pub const fn short(short: u16) -> Uuid {
        let mut whole = BASE;
        let [high, low] = short.to_be_bytes();
        whole[2] = high;
        whole[3] = low;
        Uuid(whole)
    }

    /// The 16-bit UUID this is, where it is one on the Base UUID.
    ///
    /// # Returns
    ///
    /// The 16-bit UUID, or `None` for one that has only its 128 bits.
    pub fn as_short(&self) -> Option<u16> {
        let mut base = self.0;
        base[2] = 0;
        base[3] = 0;
        (base == BASE).then(|| u16::from_be_bytes([self.0[2], self.0[3]]))
    }

    /// Reads a UUID as ATT sends it: 2 or 16 bytes, least significant
    /// first.
    ///
    /// # Arguments
    ///
    /// * `sent` - The bytes.
    ///
    /// # Returns
    ///
    /// The UUID, or `None` for a length ATT does not send.
    pub fn from_sent(sent: &[u8]) -> Option<Uuid> {
        match sent.len() {
            2 => Some(Uuid::short(u16::from_le_bytes([sent[0], sent[1]]))),
            16 => {
                let mut whole = [0; 16];
                for (to, from) in whole.iter_mut().zip(sent.iter().rev()) {
                    *to = *from;
                }
                Some(Uuid(whole))
            }
            _ => None,
        }
    }

    /// Writes this UUID as ATT sends it: as 2 bytes where it is a 16-bit
    /// one, which a server compares by value with its own 16-bit UUIDs,
    /// and as 16 otherwise, least significant first.
    ///
    /// # Arguments
    ///
    /// * `into` - Where it is written: room for 16 bytes.
    ///
    /// # Returns
    ///
    /// How many bytes were written.
    pub fn to_sent(&self, into: &mut [u8]) -> usize {
        match self.as_short() {
            Some(short) => {
                into[..2].copy_from_slice(&short.to_le_bytes());
                2
            }
            None => {
                for (to, from) in into[..16].iter_mut().zip(self.0.iter().rev())
                {
                    *to = *from;
                }
                16
            }
        }
    }
}

impl std::fmt::Display for Uuid {
    /// The UUID as it is written: 4 hexadecimal digits for a 16-bit one,
    /// and the 8-4-4-4-12 form otherwise.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(short) = self.as_short() {
            return write!(f, "{short:04x}");
        }
        for (i, byte) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                write!(f, "-")?;
            }
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// What is done where a UUID names more than one service, or more than
/// one characteristic in the service: GATT allows both, and the
/// configuration then does not say which is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Duplicates {
    /// Refused, naming the handles found: the default, which says so
    /// rather than guess.
    Refuse,
    /// The one with the lowest handle taken, as Android's
    /// `BluetoothGatt.getService(UUID)` does.
    First,
}

/// The characteristic wanted, and what it must allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    /// The UUID of the primary service it is in.
    pub service: Uuid,
    /// Its own UUID.
    pub characteristic: Uuid,
    /// What is done where either UUID names more than one.
    pub duplicates: Duplicates,
    /// Whether its value is read, with a Read Request.
    pub read: bool,
    /// Whether its value is taken as it notifies it, rather than read.
    pub notify: bool,
    /// Whether its value is written, with a Write Request.
    pub write: bool,
}

/// Why a characteristic could not be opened, read or written.
#[derive(Debug)]
pub enum Error {
    /// The socket failed.
    Io(std::io::Error),
    /// The sensor closed the connection, or it was lost.
    Disconnected,
    /// A request had no answer within [`TRANSACTION`].
    TimedOut {
        /// The request, as the specification names it.
        asked: &'static str,
    },
    /// The sensor answered a request with an Error Response.
    Refused {
        /// The request, as the specification names it.
        asked: &'static str,
        /// The handle the error names.
        handle: u16,
        /// The error code, one of [`code`]'s.
        code: u8,
    },
    /// The sensor sent something that does not read as ATT.
    Malformed {
        /// What it was answering.
        answering: &'static str,
    },
    /// The sensor has no primary service of the UUID.
    NoService,
    /// The sensor has more than one primary service of the UUID.
    SeveralServices {
        /// The first handle of each.
        handles: Vec<u16>,
    },
    /// The service has no characteristic of the UUID.
    NoCharacteristic,
    /// The service has more than one characteristic of the UUID.
    SeveralCharacteristics {
        /// The value handle of each.
        handles: Vec<u16>,
    },
    /// The characteristic does not allow what it is wanted for.
    Lacks {
        /// What it does not allow, as its property is named: Read, Write
        /// or Notify.
        property: &'static str,
        /// The properties it gives.
        properties: u8,
    },
    /// The characteristic is to notify and has no Client Characteristic
    /// Configuration descriptor to turn notifications on with.
    NoConfiguration,
    /// What was to be written is longer than one Write Request carries.
    TooLong {
        /// The most one carries: the ATT MTU less 3.
        most: usize,
    },
}

impl Error {
    /// Whether the sensor refused because the link is not paired or not
    /// encrypted, which tcspecial does not do yet.
    ///
    /// # Returns
    ///
    /// True for an authentication, authorization, encryption or key size
    /// error.
    pub fn wants_pairing(&self) -> bool {
        matches!(
            self,
            Error::Refused {
                code: code::INSUFFICIENT_AUTHENTICATION
                    | code::INSUFFICIENT_AUTHORIZATION
                    | code::INSUFFICIENT_KEY_SIZE
                    | code::INSUFFICIENT_ENCRYPTION,
                ..
            }
        )
    }
}

impl From<std::io::Error> for Error {
    /// A socket's failure, a lost connection told apart.
    fn from(e: std::io::Error) -> Error {
        match e.raw_os_error() {
            Some(
                libc::ENOTCONN
                | libc::ECONNRESET
                | libc::ECONNABORTED
                | libc::EPIPE
                | libc::EHOSTDOWN,
            ) => Error::Disconnected,
            _ => Error::Io(e),
        }
    }
}

/// An ATT error code's name, as the specification gives it.
///
/// # Arguments
///
/// * `code` - The code.
///
/// # Returns
///
/// Its name, or a word saying it is one the specification reserves or
/// leaves to a profile.
pub fn code_name(code: u8) -> &'static str {
    match code {
        code::INVALID_HANDLE => "Invalid Handle",
        code::READ_NOT_PERMITTED => "Read Not Permitted",
        code::WRITE_NOT_PERMITTED => "Write Not Permitted",
        code::INVALID_PDU => "Invalid PDU",
        code::INSUFFICIENT_AUTHENTICATION => "Insufficient Authentication",
        code::REQUEST_NOT_SUPPORTED => "Request Not Supported",
        code::INVALID_OFFSET => "Invalid Offset",
        code::INSUFFICIENT_AUTHORIZATION => "Insufficient Authorization",
        0x09 => "Prepare Queue Full",
        code::ATTRIBUTE_NOT_FOUND => "Attribute Not Found",
        code::ATTRIBUTE_NOT_LONG => "Attribute Not Long",
        code::INSUFFICIENT_KEY_SIZE => "Encryption Key Size Too Short",
        code::INVALID_LENGTH => "Invalid Attribute Value Length",
        0x0e => "Unlikely Error",
        code::INSUFFICIENT_ENCRYPTION => "Insufficient Encryption",
        0x10 => "Unsupported Group Type",
        0x11 => "Insufficient Resources",
        0x12 => "Database Out Of Sync",
        0x13 => "Value Not Allowed",
        0x80..=0x9f => "an application error",
        0xe0..=0xff => "a profile's error",
        _ => "a reserved error",
    }
}

impl std::fmt::Display for Error {
    /// What went wrong, in words for someone who knows little of ATT.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let handles = |f: &mut std::fmt::Formatter<'_>, handles: &[u16]| {
            for (i, h) in handles.iter().enumerate() {
                let comma = if i == 0 { "" } else { ", " };
                write!(f, "{comma}{h:#06x}")?;
            }
            Ok(())
        };
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Disconnected => {
                write!(f, "the sensor's connection was lost or closed")
            }
            Error::TimedOut { asked } => write!(
                f,
                "the sensor did not answer a {asked} within {} s",
                TRANSACTION.as_secs()
            ),
            Error::Refused { .. } if self.wants_pairing() => write!(
                f,
                "the sensor will give this characteristic only over a \
                 paired, encrypted link, which tcspecial does not make yet"
            ),
            Error::Refused {
                asked,
                handle,
                code,
            } => write!(
                f,
                "the sensor refused a {asked} for handle {handle:#06x}: \
                 {} (ATT error {code:#04x})",
                code_name(*code)
            ),
            Error::Malformed { answering } => write!(
                f,
                "the sensor's answer to a {answering} does not read as the \
                 attribute protocol"
            ),
            Error::NoService => write!(f, "the sensor has no such service"),
            Error::SeveralServices { handles: h } => {
                write!(
                    f,
                    "the sensor has {} services of this UUID, at ",
                    h.len()
                )?;
                handles(f, h)?;
                write!(f, ": give duplicate_uuid: first to take the first")
            }
            Error::NoCharacteristic => {
                write!(f, "the service has no such characteristic")
            }
            Error::SeveralCharacteristics { handles: h } => {
                write!(
                    f,
                    "the service has {} characteristics of this UUID, with \
                     values at ",
                    h.len()
                )?;
                handles(f, h)?;
                write!(f, ": give duplicate_uuid: first to take the first")
            }
            Error::Lacks {
                property,
                properties,
            } => write!(
                f,
                "the characteristic does not allow {property} (its \
                 properties are {properties:#04x})"
            ),
            Error::NoConfiguration => write!(
                f,
                "the characteristic has no Client Characteristic \
                 Configuration descriptor, so its notifications cannot be \
                 turned on"
            ),
            Error::TooLong { most } => write!(
                f,
                "it is longer than the {most} bytes one write to this \
                 sensor carries"
            ),
        }
    }
}

/// What a read took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// Nothing has arrived: no notification yet.
    Nothing,
    /// The value, this many bytes of it.
    Bytes(usize),
}

/// What a write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    /// It was sent.
    Sent,
    /// It was not: the last is still unanswered, or a read is being
    /// made.
    Busy,
}

/// What is shared between the reader and the writer, held under the one
/// lock every exchange is made under.
struct Exchange {
    /// Where each packet is put as it arrives.
    arrived: [u8; MOST_PACKET],
    /// Where each packet is put to be sent.
    sending: [u8; MOST_PACKET],
    /// Whether a Write Request is unanswered.
    writing: bool,
    /// The error a Write Request was answered with, kept for the next
    /// write to report.
    write_refused: Option<(u16, u8)>,
}

/// The characteristic, open.
pub struct Att {
    /// The connection.
    socket: OwnedFd,
    /// The ATT MTU agreed: the most a packet may be.
    mtu: usize,
    /// The handle of the characteristic's value.
    value: u16,
    /// Whether its value is taken as it notifies it.
    notify: bool,
    /// The buffers and the state of the exchange.
    exchange: Mutex<Exchange>,
}

/// A request's name, as the specification gives it, for the messages.
///
/// # Arguments
///
/// * `opcode` - The request's operation code.
///
/// # Returns
///
/// Its name.
fn request_name(opcode: u8) -> &'static str {
    match opcode {
        op::MTU_REQ => "Exchange MTU Request",
        op::FIND_INFO_REQ => "Find Information Request",
        op::FIND_BY_TYPE_REQ => "Find By Type Value Request",
        op::READ_BY_TYPE_REQ => "Read By Type Request",
        op::READ_REQ => "Read Request",
        op::READ_BLOB_REQ => "Read Blob Request",
        op::WRITE_REQ => "Write Request",
        _ => "request",
    }
}

/// The response a request is answered with.
///
/// # Arguments
///
/// * `opcode` - The request's operation code.
///
/// # Returns
///
/// The response's operation code.
fn response_to(opcode: u8) -> u8 {
    match opcode {
        op::MTU_REQ => op::MTU_RSP,
        op::FIND_INFO_REQ => op::FIND_INFO_RSP,
        op::FIND_BY_TYPE_REQ => op::FIND_BY_TYPE_RSP,
        op::READ_BY_TYPE_REQ => op::READ_BY_TYPE_RSP,
        op::READ_REQ => op::READ_RSP,
        op::READ_BLOB_REQ => op::READ_BLOB_RSP,
        op::WRITE_REQ => op::WRITE_RSP,
        // Every other request's response is the next code, as Vol 3 Part
        // F 3.4.8 numbers them.
        other => other.wrapping_add(1),
    }
}

/// Sends one packet.
///
/// # Arguments
///
/// * `socket` - The connection.
/// * `packet` - The packet.
///
/// # Errors
///
/// Where the system refused it, or sent less than all of it.
fn send(socket: &OwnedFd, packet: &[u8]) -> Result<(), Error> {
    // SAFETY: send reads as many bytes as it is told from a slice that
    // holds them, on a descriptor this owns.
    let sent = unsafe {
        libc::send(
            socket.as_raw_fd(),
            packet.as_ptr().cast(),
            packet.len(),
            libc::MSG_NOSIGNAL,
        )
    };
    if sent < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if sent as usize != packet.len() {
        return Err(Error::Io(std::io::Error::new(
            std::io::ErrorKind::WriteZero,
            "the socket took less than the whole packet",
        )));
    }
    Ok(())
}

/// Takes one packet, waiting for it until `until` where one is given.
///
/// # Arguments
///
/// * `socket` - The connection.
/// * `into`   - Where it is put.
/// * `until`  - When to stop waiting; `None` takes only what has arrived.
/// * `peek`   - Whether to leave it there, to be taken again.
///
/// # Returns
///
/// How long it is, or `None` where nothing came.
///
/// # Errors
///
/// Where the system failed, or the connection is gone.
fn receive(
    socket: &OwnedFd,
    into: &mut [u8],
    until: Option<Instant>,
    peek: bool,
) -> Result<Option<usize>, Error> {
    loop {
        if let Some(until) = until {
            let left = until.saturating_duration_since(Instant::now());
            let mut set = [Watch::new(
                Source::from_raw_fd(socket.as_raw_fd()),
                Ready::READ,
            )];
            match wait(&mut set, Some(left)) {
                Ok(0) => return Ok(None),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                    continue
                }
                Err(e) => return Err(e.into()),
            }
        }
        let flags = libc::MSG_DONTWAIT | if peek { libc::MSG_PEEK } else { 0 };
        // SAFETY: recv writes at most as many bytes as it is told into a
        // slice that has room for them, on a descriptor this owns.
        let got = unsafe {
            libc::recv(
                socket.as_raw_fd(),
                into.as_mut_ptr().cast(),
                into.len(),
                flags,
            )
        };
        if got > 0 {
            return Ok(Some(got as usize));
        }
        if got == 0 {
            // A packet socket says nought only when the other end has
            // gone: ATT has no empty packet.
            return Err(Error::Disconnected);
        }
        let e = std::io::Error::last_os_error();
        match e.kind() {
            std::io::ErrorKind::WouldBlock if until.is_none() => {
                return Ok(None)
            }
            // Woken by something that was gone again when looked for.
            std::io::ErrorKind::WouldBlock
            | std::io::ErrorKind::Interrupted => continue,
            _ => return Err(e.into()),
        }
    }
}

/// Reads a little-endian 16-bit number at a place in a packet.
///
/// # Arguments
///
/// * `packet` - The packet.
/// * `at`     - Where the number starts.
///
/// # Returns
///
/// The number, or `None` where the packet is too short to hold it.
fn u16_at(packet: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*packet.get(at)?, *packet.get(at + 1)?]))
}

/// Answers what the sensor sent that is not an answer to tcspecial: a
/// request is refused, as a server with no attributes refuses it, an
/// indication confirmed, and anything else let go.
///
/// # Arguments
///
/// * `socket`  - The connection.
/// * `packet`  - What arrived.
/// * `sending` - Room for the answer.
///
/// # Errors
///
/// Where the answer could not be sent.
fn answer_the_sensor(
    socket: &OwnedFd,
    packet: &[u8],
    sending: &mut [u8],
) -> Result<(), Error> {
    let opcode = packet[0];
    let refusal = match opcode {
        op::MTU_REQ => {
            sending[0] = op::MTU_RSP;
            sending[1..3].copy_from_slice(&MTU_OFFERED.to_le_bytes());
            return send(socket, &sending[..3]);
        }
        op::INDICATION => {
            sending[0] = op::CONFIRMATION;
            return send(socket, &sending[..1]);
        }
        // Asking what tcspecial holds: it holds nothing.
        op::FIND_INFO_REQ
        | op::FIND_BY_TYPE_REQ
        | op::READ_BY_TYPE_REQ
        | op::READ_BY_GROUP_REQ => code::ATTRIBUTE_NOT_FOUND,
        op::READ_REQ
        | op::READ_BLOB_REQ
        | op::READ_MULTIPLE_REQ
        | op::WRITE_REQ
        | op::PREPARE_WRITE_REQ
        | op::EXECUTE_WRITE_REQ
        | op::READ_MULTIPLE_VARIABLE_REQ => code::REQUEST_NOT_SUPPORTED,
        // A command, a notification, a confirmation or a response nothing
        // asked for: none is answered.
        _ => return Ok(()),
    };
    sending[0] = op::ERROR;
    sending[1] = opcode;
    let handle = u16_at(packet, 1).unwrap_or(0);
    sending[2..4].copy_from_slice(&handle.to_le_bytes());
    sending[4] = refusal;
    send(socket, &sending[..5])
}

/// One request made and its answer waited for, while the connection is
/// being opened: everything else that arrives meanwhile is answered and
/// let go.
///
/// # Arguments
///
/// * `socket`  - The connection.
/// * `request` - The request, whole.
/// * `into`    - Where the answer is put.
/// * `sending` - Room for answers to the sensor's own requests.
///
/// # Returns
///
/// How long the answer is.
///
/// # Errors
///
/// [`Error::Refused`] for an Error Response, [`Error::TimedOut`] for no
/// answer, and the socket's failures.
fn ask(
    socket: &OwnedFd,
    request: &[u8],
    into: &mut [u8],
    sending: &mut [u8],
) -> Result<usize, Error> {
    send(socket, request)?;
    answer(socket, request[0], into, sending)
}

/// Waits for the answer to a request already sent, answering and letting
/// go of everything else that arrives meanwhile.
///
/// # Arguments
///
/// * `socket`  - The connection.
/// * `opcode`  - The request's operation code.
/// * `into`    - Where the answer is put.
/// * `sending` - Room for answers to the sensor's own requests.
///
/// # Returns
///
/// How long the answer is.
///
/// # Errors
///
/// As for [`ask`].
fn answer(
    socket: &OwnedFd,
    opcode: u8,
    into: &mut [u8],
    sending: &mut [u8],
) -> Result<usize, Error> {
    let asked = request_name(opcode);
    let until = Instant::now() + TRANSACTION;
    loop {
        let Some(n) = receive(socket, into, Some(until), false)? else {
            return Err(Error::TimedOut { asked });
        };
        let packet = &into[..n];
        if packet[0] == response_to(opcode) {
            return Ok(n);
        }
        if packet[0] == op::ERROR && packet.get(1) == Some(&opcode) {
            return Err(match (u16_at(packet, 2), packet.get(4)) {
                (Some(handle), Some(&code)) => Error::Refused {
                    asked,
                    handle,
                    code,
                },
                _ => Error::Malformed { answering: asked },
            });
        }
        answer_the_sensor(socket, packet, sending)?;
    }
}

/// The UUIDs at the declarations a Read By Type or Find Information
/// response lists, and their handles, taken over every response a range
/// of handles needs.
///
/// # Arguments
///
/// * `socket` - The connection.
/// * `start`  - The first handle.
/// * `end`    - The last handle.
/// * `opcode` - The request: [`op::READ_BY_TYPE_REQ`] for characteristic
///              declarations, [`op::FIND_INFO_REQ`] for descriptors.
/// * `buffer` - Room for the packets.
/// * `found`  - Called with each entry's handle and the bytes after it.
///
/// # Errors
///
/// As for [`ask`], but for Attribute Not Found, which ends the list.
fn list(
    socket: &OwnedFd,
    start: u16,
    end: u16,
    opcode: u8,
    buffer: &mut [u8; MOST_PACKET],
    mut found: impl FnMut(u16, &[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    let asked = request_name(opcode);
    let mut sending = [0u8; 32];
    let mut from = start;
    while from <= end && from != 0 {
        let mut request = [0u8; 7];
        request[0] = opcode;
        request[1..3].copy_from_slice(&from.to_le_bytes());
        request[3..5].copy_from_slice(&end.to_le_bytes());
        let length = if opcode == op::READ_BY_TYPE_REQ {
            request[5..7]
                .copy_from_slice(&declaration::CHARACTERISTIC.to_le_bytes());
            7
        } else {
            5
        };
        let n = match ask(socket, &request[..length], buffer, &mut sending) {
            Ok(n) => n,
            Err(Error::Refused {
                code: code::ATTRIBUTE_NOT_FOUND,
                ..
            }) => return Ok(()),
            Err(e) => return Err(e),
        };
        let packet = &buffer[..n];
        // Each entry's length: given for Read By Type, and said by a
        // format for Find Information, 1 for 16-bit UUIDs and 2 for
        // 128-bit.
        let each = match (opcode, packet.get(1)) {
            (op::READ_BY_TYPE_REQ, Some(&each)) => each as usize,
            (_, Some(1)) => 4,
            (_, Some(2)) => 18,
            _ => 0,
        };
        if each < 3 || (n - 2) % each != 0 || n == 2 {
            return Err(Error::Malformed { answering: asked });
        }
        let mut last = from;
        for entry in packet[2..].chunks(each) {
            let handle = u16::from_le_bytes([entry[0], entry[1]]);
            if handle < from {
                return Err(Error::Malformed { answering: asked });
            }
            found(handle, &entry[2..])?;
            last = handle;
        }
        from = last.wrapping_add(1);
    }
    Ok(())
}

/// A characteristic's declaration, as discovery finds it.
#[derive(Debug, Clone, Copy)]
struct Declared {
    /// The declaration's own handle.
    handle: u16,
    /// Its properties.
    properties: u8,
    /// The handle of its value.
    value: u16,
    /// Its UUID.
    uuid: Uuid,
}

/// Picks one from what a UUID named, as `duplicates` says.
///
/// # Arguments
///
/// * `found`      - What was found, in the order of its handles.
/// * `duplicates` - What is done where there is more than one.
///
/// # Returns
///
/// The one, or `None` where there was none.
///
/// # Errors
///
/// The handles of all of them, where there is more than one and
/// duplicates are refused.
fn one_of<T: Copy>(
    found: &[T],
    duplicates: Duplicates,
) -> Result<Option<T>, ()> {
    match (found, duplicates) {
        ([], _) => Ok(None),
        ([one], _) | ([one, ..], Duplicates::First) => Ok(Some(*one)),
        (_, Duplicates::Refuse) => Err(()),
    }
}

impl Att {
    /// Opens the characteristic on a connection: agrees the MTU, finds
    /// the service and the characteristic, checks it allows what it is
    /// wanted for, and turns its notifications on where it is to notify.
    ///
    /// # Arguments
    ///
    /// * `socket` - The connection, on ATT's channel.
    /// * `wanted` - The characteristic, and what it must allow.
    ///
    /// # Returns
    ///
    /// It, open.
    ///
    /// # Errors
    ///
    /// Why it could not be found or does not allow what is wanted, and
    /// the connection's failures.
    pub fn open(socket: OwnedFd, wanted: &Wanted) -> Result<Att, Error> {
        let mut buffer = [0u8; MOST_PACKET];
        let mut sending = [0u8; MOST_PACKET];

        // The MTU, agreed as the lesser of the two offered. A sensor that
        // will not exchange it keeps the least.
        let mut request = [0u8; 3];
        request[0] = op::MTU_REQ;
        request[1..3].copy_from_slice(&MTU_OFFERED.to_le_bytes());
        let mtu = match ask(&socket, &request, &mut buffer, &mut sending) {
            Ok(n) => {
                let theirs =
                    u16_at(&buffer[..n], 1).ok_or(Error::Malformed {
                        answering: "Exchange MTU Request",
                    })?;
                theirs.clamp(MTU_LEAST, MTU_OFFERED)
            }
            Err(Error::Refused {
                code: code::REQUEST_NOT_SUPPORTED,
                ..
            }) => MTU_LEAST,
            Err(e) => return Err(e),
        };

        let services = Self::services(&socket, wanted.service, &mut buffer)?;
        let firsts: Vec<u16> = services.iter().map(|s| s.0).collect();
        let (start, end) = match one_of(&services, wanted.duplicates) {
            Ok(Some(service)) => service,
            Ok(None) => return Err(Error::NoService),
            Err(()) => return Err(Error::SeveralServices { handles: firsts }),
        };

        // Every characteristic of the service, in handle order: the one
        // after the one wanted says where its descriptors end.
        let mut declared = Vec::new();
        list(
            &socket,
            start,
            end,
            op::READ_BY_TYPE_REQ,
            &mut buffer,
            |handle, rest| {
                let malformed = Error::Malformed {
                    answering: "Read By Type Request",
                };
                let (Some(&properties), Some(value), Some(uuid)) = (
                    rest.first(),
                    u16_at(rest, 1),
                    rest.get(3..).and_then(Uuid::from_sent),
                ) else {
                    return Err(malformed);
                };
                declared.push(Declared {
                    handle,
                    properties,
                    value,
                    uuid,
                });
                Ok(())
            },
        )?;
        let matching: Vec<Declared> = declared
            .iter()
            .copied()
            .filter(|d| d.uuid == wanted.characteristic)
            .collect();
        let chosen = match one_of(&matching, wanted.duplicates) {
            Ok(Some(chosen)) => chosen,
            Ok(None) => return Err(Error::NoCharacteristic),
            Err(()) => {
                return Err(Error::SeveralCharacteristics {
                    handles: matching.iter().map(|d| d.value).collect(),
                })
            }
        };
        for (needed, bit, property) in [
            (wanted.read, property::READ, "Read"),
            (wanted.notify, property::NOTIFY, "Notify"),
            (wanted.write, property::WRITE, "Write"),
        ] {
            if needed && chosen.properties & bit == 0 {
                return Err(Error::Lacks {
                    property,
                    properties: chosen.properties,
                });
            }
        }

        if wanted.notify {
            let last = declared
                .iter()
                .find(|d| d.handle > chosen.handle)
                .map_or(end, |next| next.handle - 1);
            let mut configuration = None;
            list(
                &socket,
                chosen.value.saturating_add(1),
                last,
                op::FIND_INFO_REQ,
                &mut buffer,
                |handle, uuid| {
                    if configuration.is_none()
                        && Uuid::from_sent(uuid)
                            == Some(Uuid::short(
                                declaration::CLIENT_CONFIGURATION,
                            ))
                    {
                        configuration = Some(handle);
                    }
                    Ok(())
                },
            )?;
            let configuration = configuration.ok_or(Error::NoConfiguration)?;
            // Notifications on: bit 0 of the configuration's value.
            let mut request = [0u8; 5];
            request[0] = op::WRITE_REQ;
            request[1..3].copy_from_slice(&configuration.to_le_bytes());
            request[3..5].copy_from_slice(&1u16.to_le_bytes());
            ask(&socket, &request, &mut buffer, &mut sending)?;
        }

        Ok(Att {
            socket,
            mtu: mtu as usize,
            value: chosen.value,
            notify: wanted.notify,
            exchange: Mutex::new(Exchange {
                arrived: [0; MOST_PACKET],
                sending: [0; MOST_PACKET],
                writing: false,
                write_refused: None,
            }),
        })
    }

    /// Every primary service of a UUID: its first and last handles.
    ///
    /// # Arguments
    ///
    /// * `socket`  - The connection.
    /// * `service` - The UUID.
    /// * `buffer`  - Room for the packets.
    ///
    /// # Returns
    ///
    /// Each service's first and last handles, in order.
    ///
    /// # Errors
    ///
    /// As for [`ask`], but for Attribute Not Found, which ends the list.
    fn services(
        socket: &OwnedFd,
        service: Uuid,
        buffer: &mut [u8; MOST_PACKET],
    ) -> Result<Vec<(u16, u16)>, Error> {
        let asked = request_name(op::FIND_BY_TYPE_REQ);
        let mut sending = [0u8; 32];
        let mut found = Vec::new();
        let mut from: u16 = 1;
        loop {
            let mut request = [0u8; 7 + 16];
            request[0] = op::FIND_BY_TYPE_REQ;
            request[1..3].copy_from_slice(&from.to_le_bytes());
            request[3..5].copy_from_slice(&0xffffu16.to_le_bytes());
            request[5..7]
                .copy_from_slice(&declaration::PRIMARY_SERVICE.to_le_bytes());
            let length = 7 + service.to_sent(&mut request[7..]);
            let n = match ask(socket, &request[..length], buffer, &mut sending)
            {
                Ok(n) => n,
                Err(Error::Refused {
                    code: code::ATTRIBUTE_NOT_FOUND,
                    ..
                }) => return Ok(found),
                Err(e) => return Err(e),
            };
            if n < 5 || (n - 1) % 4 != 0 {
                return Err(Error::Malformed { answering: asked });
            }
            let mut last = from;
            for entry in buffer[1..n].chunks(4) {
                let first = u16::from_le_bytes([entry[0], entry[1]]);
                let end = u16::from_le_bytes([entry[2], entry[3]]);
                if first < from || end < first {
                    return Err(Error::Malformed { answering: asked });
                }
                found.push((first, end));
                last = end;
            }
            if last == 0xffff {
                return Ok(found);
            }
            from = last + 1;
        }
    }

    /// The descriptor to wait on: readable when something has arrived.
    ///
    /// # Returns
    ///
    /// The connection's descriptor.
    pub fn source(&self) -> Source {
        Source::from_raw_fd(self.socket.as_raw_fd())
    }

    /// The ATT MTU agreed with the sensor.
    ///
    /// # Returns
    ///
    /// The most one packet may be, in bytes.
    pub fn mtu(&self) -> usize {
        self.mtu
    }

    /// The handle of the characteristic's value.
    ///
    /// # Returns
    ///
    /// The handle.
    pub fn value_handle(&self) -> u16 {
        self.value
    }

    /// Takes the value: the newest notification that has arrived where
    /// the characteristic notifies, and a read of it otherwise, waited
    /// for.
    ///
    /// # Arguments
    ///
    /// * `into` - Where it is put: room for [`MOST_VALUE`] bytes holds
    ///            any.
    ///
    /// # Returns
    ///
    /// What was taken.
    ///
    /// # Errors
    ///
    /// The sensor's refusal, a value longer than `into`, and the
    /// connection's failures.
    pub fn take(&self, into: &mut [u8]) -> Result<Taken, Error> {
        let mut exchange = match self.exchange.lock() {
            Ok(exchange) => exchange,
            Err(poisoned) => poisoned.into_inner(),
        };
        let exchange = &mut *exchange;
        if self.notify {
            return self.notified(exchange, into);
        }
        // One request outstanding at a time: a write's answer first.
        if exchange.writing {
            self.write_answered(exchange, true)?;
        }
        self.read(exchange, into).map(Taken::Bytes)
    }

    /// Takes every packet that has arrived, keeping the last notification
    /// of the value.
    ///
    /// # Arguments
    ///
    /// * `exchange` - The exchange, locked.
    /// * `into`     - Where the value is put.
    ///
    /// # Returns
    ///
    /// The newest notification's value, or nothing where none came.
    ///
    /// # Errors
    ///
    /// A notification longer than `into`, and the connection's failures.
    fn notified(
        &self,
        exchange: &mut Exchange,
        into: &mut [u8],
    ) -> Result<Taken, Error> {
        let mut taken = Taken::Nothing;
        while let Some(n) =
            receive(&self.socket, &mut exchange.arrived, None, false)?
        {
            let packet = &exchange.arrived[..n];
            match packet[0] {
                op::NOTIFICATION if u16_at(packet, 1) == Some(self.value) => {
                    let value = &packet[3..];
                    if value.len() > into.len() {
                        return Err(Error::TooLong { most: into.len() });
                    }
                    into[..value.len()].copy_from_slice(value);
                    taken = Taken::Bytes(value.len());
                }
                _ => self.settle(exchange, n)?,
            }
        }
        Ok(taken)
    }

    /// Deals with a packet that is not what the caller waits for: a
    /// write's answer is taken, and the sensor's own requests answered.
    ///
    /// # Arguments
    ///
    /// * `exchange` - The exchange, locked, the packet in its `arrived`.
    /// * `n`        - The packet's length.
    ///
    /// # Errors
    ///
    /// Where an answer could not be sent.
    fn settle(&self, exchange: &mut Exchange, n: usize) -> Result<(), Error> {
        let packet = &exchange.arrived[..n];
        match packet[0] {
            op::WRITE_RSP if exchange.writing => exchange.writing = false,
            op::ERROR
                if exchange.writing
                    && packet.get(1) == Some(&op::WRITE_REQ) =>
            {
                exchange.writing = false;
                exchange.write_refused = Some((
                    u16_at(packet, 2).unwrap_or(self.value),
                    packet.get(4).copied().unwrap_or(0),
                ));
            }
            _ => {
                answer_the_sensor(&self.socket, packet, &mut exchange.sending)?
            }
        }
        Ok(())
    }

    /// Takes the answer to the Write Request outstanding.
    ///
    /// # Arguments
    ///
    /// * `exchange` - The exchange, locked.
    /// * `wait`     - Whether to wait for it, or take only what has
    ///                arrived, stopping at a notification, which the
    ///                reader takes.
    ///
    /// # Errors
    ///
    /// [`Error::TimedOut`] where waited for and not answered, and the
    /// connection's failures.
    fn write_answered(
        &self,
        exchange: &mut Exchange,
        wait: bool,
    ) -> Result<(), Error> {
        let until = wait.then(|| Instant::now() + TRANSACTION);
        while exchange.writing {
            let mut first = [0u8; 1];
            let Some(_) = receive(&self.socket, &mut first, until, true)?
            else {
                if wait {
                    return Err(Error::TimedOut {
                        asked: "Write Request",
                    });
                }
                return Ok(());
            };
            if !wait && first[0] == op::NOTIFICATION {
                return Ok(());
            }
            let Some(n) =
                receive(&self.socket, &mut exchange.arrived, None, false)?
            else {
                continue;
            };
            self.settle(exchange, n)?;
        }
        Ok(())
    }

    /// Reads the value: a Read Request, then Read Blob Requests while each
    /// answer is as long as a packet allows.
    ///
    /// # Arguments
    ///
    /// * `exchange` - The exchange, locked.
    /// * `into`     - Where the value is put.
    ///
    /// # Returns
    ///
    /// How long the value is.
    ///
    /// # Errors
    ///
    /// The sensor's refusal, a value longer than `into`, and the
    /// connection's failures.
    fn read(
        &self,
        exchange: &mut Exchange,
        into: &mut [u8],
    ) -> Result<usize, Error> {
        let most = self.mtu - 1;
        let mut length = 0;
        loop {
            let (opcode, size) = if length == 0 {
                exchange.sending[0] = op::READ_REQ;
                exchange.sending[1..3]
                    .copy_from_slice(&self.value.to_le_bytes());
                (op::READ_REQ, 3)
            } else {
                exchange.sending[0] = op::READ_BLOB_REQ;
                exchange.sending[1..3]
                    .copy_from_slice(&self.value.to_le_bytes());
                exchange.sending[3..5]
                    .copy_from_slice(&(length as u16).to_le_bytes());
                (op::READ_BLOB_REQ, 5)
            };
            send(&self.socket, &exchange.sending[..size])?;
            let n = match answer(
                &self.socket,
                opcode,
                &mut exchange.arrived,
                &mut exchange.sending,
            ) {
                Ok(n) => n,
                // A value exactly as long as a packet allows has nothing
                // after it, which a sensor may say either way.
                Err(Error::Refused {
                    code: code::INVALID_OFFSET | code::ATTRIBUTE_NOT_LONG,
                    ..
                }) if length > 0 => return Ok(length),
                Err(e) => return Err(e),
            };
            let part = &exchange.arrived[1..n];
            if length + part.len() > into.len() {
                return Err(Error::TooLong { most: into.len() });
            }
            into[length..length + part.len()].copy_from_slice(part);
            length += part.len();
            if part.len() < most || length >= MOST_VALUE {
                return Ok(length);
            }
        }
    }

    /// Writes the value with a Write Request, whose answer is taken by
    /// the next read or write.
    ///
    /// # Arguments
    ///
    /// * `data` - The value.
    ///
    /// # Returns
    ///
    /// Whether it was sent: not while a read is being made or the last
    /// write is unanswered.
    ///
    /// # Errors
    ///
    /// The error the last write was answered with, a value longer than one
    /// Write Request carries, and the connection's failures.
    pub fn write(&self, data: &[u8]) -> Result<Sent, Error> {
        let mut exchange = match self.exchange.try_lock() {
            Ok(exchange) => exchange,
            Err(TryLockError::WouldBlock) => return Ok(Sent::Busy),
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        };
        let exchange = &mut *exchange;
        if exchange.writing {
            self.write_answered(exchange, false)?;
        }
        if let Some((handle, code)) = exchange.write_refused.take() {
            return Err(Error::Refused {
                asked: "Write Request",
                handle,
                code,
            });
        }
        if exchange.writing {
            return Ok(Sent::Busy);
        }
        let most = self.mtu - 3;
        if data.len() > most {
            return Err(Error::TooLong { most });
        }
        exchange.sending[0] = op::WRITE_REQ;
        exchange.sending[1..3].copy_from_slice(&self.value.to_le_bytes());
        exchange.sending[3..3 + data.len()].copy_from_slice(data);
        send(&self.socket, &exchange.sending[..3 + data.len()])?;
        exchange.writing = true;
        Ok(Sent::Sent)
    }
}

#[cfg(test)]
pub mod tests {
    //! A GATT server played over a Unix packet socket, and the client held
    //! to it.

    use super::*;
    use std::os::fd::FromRawFd;
    use std::sync::Arc;
    use std::thread::JoinHandle;

    /// One attribute of the server played.
    #[derive(Debug, Clone)]
    pub struct Attribute {
        /// Its handle.
        pub handle: u16,
        /// Its type.
        pub kind: Uuid,
        /// Its value.
        pub value: Vec<u8>,
        /// The error a read or write of it is answered with, if any.
        pub refuse: Option<u8>,
    }

    /// A GATT server's attributes, in handle order, built a service and a
    /// characteristic at a time.
    #[derive(Debug, Clone, Default)]
    pub struct Table {
        /// The attributes.
        pub attributes: Vec<Attribute>,
    }

    impl Table {
        /// The next free handle.
        ///
        /// # Returns
        ///
        /// One past the last.
        fn next(&self) -> u16 {
            self.attributes.last().map_or(1, |a| a.handle + 1)
        }

        /// Adds a primary service.
        ///
        /// # Arguments
        ///
        /// * `uuid` - Its UUID.
        ///
        /// # Returns
        ///
        /// The table.
        pub fn service(mut self, uuid: Uuid) -> Table {
            let mut value = [0u8; 16];
            let n = uuid.to_sent(&mut value);
            self.attributes.push(Attribute {
                handle: self.next(),
                kind: Uuid::short(declaration::PRIMARY_SERVICE),
                value: value[..n].to_vec(),
                refuse: None,
            });
            self
        }

        /// Adds a characteristic to the last service: its declaration,
        /// its value and, where it notifies, its configuration.
        ///
        /// # Arguments
        ///
        /// * `uuid`       - Its UUID.
        /// * `properties` - Its properties.
        /// * `value`      - Its value.
        ///
        /// # Returns
        ///
        /// The table.
        pub fn characteristic(
            mut self,
            uuid: Uuid,
            properties: u8,
            value: &[u8],
        ) -> Table {
            let handle = self.next();
            let mut declared = vec![properties];
            declared.extend_from_slice(&(handle + 1).to_le_bytes());
            let mut sent = [0u8; 16];
            let n = uuid.to_sent(&mut sent);
            declared.extend_from_slice(&sent[..n]);
            self.attributes.push(Attribute {
                handle,
                kind: Uuid::short(declaration::CHARACTERISTIC),
                value: declared,
                refuse: None,
            });
            self.attributes.push(Attribute {
                handle: handle + 1,
                kind: uuid,
                value: value.to_vec(),
                refuse: None,
            });
            if properties & property::NOTIFY != 0 {
                self.attributes.push(Attribute {
                    handle: handle + 2,
                    kind: Uuid::short(declaration::CLIENT_CONFIGURATION),
                    value: vec![0, 0],
                    refuse: None,
                });
            }
            self
        }

        /// Makes a characteristic's value refused with an error.
        ///
        /// # Arguments
        ///
        /// * `uuid` - The characteristic's UUID; the first of it.
        /// * `code` - The error.
        ///
        /// # Returns
        ///
        /// The table.
        pub fn refusing(mut self, uuid: Uuid, code: u8) -> Table {
            let value = self
                .attributes
                .iter_mut()
                .find(|a| a.kind == uuid)
                .expect("a value of the UUID");
            value.refuse = Some(code);
            self
        }

        /// The last handle of the service a handle starts.
        ///
        /// # Arguments
        ///
        /// * `first` - The service's declaration's handle.
        ///
        /// # Returns
        ///
        /// The handle before the next service, or the last there is.
        fn service_end(&self, first: u16) -> u16 {
            self.attributes
                .iter()
                .find(|a| {
                    a.handle > first
                        && a.kind == Uuid::short(declaration::PRIMARY_SERVICE)
                })
                .map_or(0xffff, |next| next.handle - 1)
        }
    }

    /// What the server played saw and holds, for a test to look at.
    #[derive(Debug, Default)]
    pub struct Seen {
        /// The values written, with their handles.
        pub written: Vec<(u16, Vec<u8>)>,
        /// What tcspecial answered the server's own requests with.
        pub answers: Vec<Vec<u8>>,
    }

    /// A server played over one end of a socket pair.
    pub struct Server {
        /// The server's end, shared with its thread, to send on.
        pub end: Arc<OwnedFd>,
        /// What it saw.
        pub seen: Arc<Mutex<Seen>>,
        /// Its thread, which ends when the client's end is closed.
        thread: Option<JoinHandle<()>>,
    }

    impl Server {
        /// Waits for the server to take everything the client sent and
        /// end, which it does once the client's end is closed.
        ///
        /// # Returns
        ///
        /// What it saw.
        pub fn finish(mut self) -> Seen {
            if let Some(thread) = self.thread.take() {
                thread.join().expect("the server ends");
            }
            std::mem::take(&mut *self.seen.lock().expect("seen"))
        }
    }

    impl Drop for Server {
        /// Waits for the server's thread, which ends with the client.
        fn drop(&mut self) {
            // SAFETY: shutdown takes a descriptor this owns.
            unsafe { libc::shutdown(self.end.as_raw_fd(), libc::SHUT_RDWR) };
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// A Unix packet socket pair: what an L2CAP socket on ATT's channel
    /// is, as far as ATT can tell.
    ///
    /// # Returns
    ///
    /// The two ends.
    pub fn pair() -> (OwnedFd, OwnedFd) {
        let mut fds = [0; 2];
        // SAFETY: socketpair writes two descriptors into the array.
        let made = unsafe {
            libc::socketpair(
                libc::AF_UNIX,
                libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
                0,
                fds.as_mut_ptr(),
            )
        };
        assert_eq!(made, 0, "a socket pair");
        // SAFETY: each is a new descriptor, owned by nothing else.
        unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
    }

    /// Sends an Error Response.
    ///
    /// # Arguments
    ///
    /// * `end`    - The server's end.
    /// * `opcode` - The request refused.
    /// * `handle` - The handle named.
    /// * `code`   - The error.
    fn refuse(end: &OwnedFd, opcode: u8, handle: u16, code: u8) {
        let h = handle.to_le_bytes();
        send(end, &[op::ERROR, opcode, h[0], h[1], code]).expect("sent");
    }

    /// Plays a GATT server with the table's attributes until the client's
    /// end closes.
    ///
    /// # Arguments
    ///
    /// * `table` - Its attributes.
    /// * `mtu`   - The MTU it offers.
    ///
    /// # Returns
    ///
    /// The client's end, and the server.
    pub fn serve(table: Table, mtu: u16) -> (OwnedFd, Server) {
        let (client, server) = pair();
        let end = Arc::new(server);
        let seen = Arc::new(Mutex::new(Seen::default()));
        let thread = {
            let end = end.clone();
            let seen = seen.clone();
            std::thread::spawn(move || {
                let mut table = table;
                let mut buffer = [0u8; 600];
                let mtu = mtu.min(MTU_OFFERED) as usize;
                loop {
                    // Until the client's end closes: an hour is for ever
                    // to a test.
                    let until = Instant::now() + Duration::from_secs(3600);
                    let n = match receive(&end, &mut buffer, Some(until), false)
                    {
                        Ok(Some(n)) => n,
                        _ => return,
                    };
                    let packet = buffer[..n].to_vec();
                    answer_as_server(&end, &mut table, &seen, mtu, &packet);
                }
            })
        };
        (
            client,
            Server {
                end,
                seen,
                thread: Some(thread),
            },
        )
    }

    /// Answers one packet as the server.
    ///
    /// # Arguments
    ///
    /// * `end`    - The server's end.
    /// * `table`  - Its attributes.
    /// * `seen`   - What it saw.
    /// * `mtu`    - The MTU agreed.
    /// * `packet` - What arrived.
    fn answer_as_server(
        end: &OwnedFd,
        table: &mut Table,
        seen: &Mutex<Seen>,
        mtu: usize,
        packet: &[u8],
    ) {
        let opcode = packet[0];
        let u16_of = |at| u16_at(packet, at).unwrap_or(0);
        match opcode {
            op::MTU_REQ => {
                let m = (mtu as u16).to_le_bytes();
                send(end, &[op::MTU_RSP, m[0], m[1]]).expect("sent");
            }
            op::FIND_BY_TYPE_REQ => {
                let (from, to) = (u16_of(1), u16_of(3));
                let wanted = &packet[7..];
                let mut out = vec![op::FIND_BY_TYPE_RSP];
                for a in &table.attributes {
                    if a.handle >= from
                        && a.handle <= to
                        && a.kind == Uuid::short(declaration::PRIMARY_SERVICE)
                        && Uuid::from_sent(&a.value) == Uuid::from_sent(wanted)
                        && out.len() + 4 <= mtu
                    {
                        out.extend_from_slice(&a.handle.to_le_bytes());
                        out.extend_from_slice(
                            &table.service_end(a.handle).to_le_bytes(),
                        );
                    }
                }
                if out.len() == 1 {
                    refuse(end, opcode, from, code::ATTRIBUTE_NOT_FOUND);
                } else {
                    send(end, &out).expect("sent");
                }
            }
            op::READ_BY_TYPE_REQ => {
                let (from, to) = (u16_of(1), u16_of(3));
                let kind = Uuid::from_sent(&packet[5..]);
                let mut out = vec![op::READ_BY_TYPE_RSP, 0];
                for a in &table.attributes {
                    if a.handle < from || a.handle > to || Some(a.kind) != kind
                    {
                        continue;
                    }
                    let each = 2 + a.value.len();
                    // One length to a response: stop at the first that
                    // differs, or that would not fit.
                    if (out[1] != 0 && out[1] as usize != each)
                        || out.len() + each > mtu
                    {
                        break;
                    }
                    out[1] = each as u8;
                    out.extend_from_slice(&a.handle.to_le_bytes());
                    out.extend_from_slice(&a.value);
                }
                if out[1] == 0 {
                    refuse(end, opcode, from, code::ATTRIBUTE_NOT_FOUND);
                } else {
                    send(end, &out).expect("sent");
                }
            }
            op::FIND_INFO_REQ => {
                let (from, to) = (u16_of(1), u16_of(3));
                let mut out = vec![op::FIND_INFO_RSP, 0];
                for a in &table.attributes {
                    if a.handle < from || a.handle > to {
                        continue;
                    }
                    let format =
                        if a.kind.as_short().is_some() { 1 } else { 2 };
                    if (out[1] != 0 && out[1] != format)
                        || out.len() + 2 + 16 > mtu
                    {
                        break;
                    }
                    out[1] = format;
                    out.extend_from_slice(&a.handle.to_le_bytes());
                    let mut uuid = [0u8; 16];
                    let n = a.kind.to_sent(&mut uuid);
                    out.extend_from_slice(&uuid[..n]);
                }
                if out[1] == 0 {
                    refuse(end, opcode, from, code::ATTRIBUTE_NOT_FOUND);
                } else {
                    send(end, &out).expect("sent");
                }
            }
            op::READ_REQ | op::READ_BLOB_REQ => {
                let handle = u16_of(1);
                let offset = if opcode == op::READ_BLOB_REQ {
                    u16_of(3)
                } else {
                    0
                } as usize;
                let Some(a) =
                    table.attributes.iter().find(|a| a.handle == handle)
                else {
                    return refuse(end, opcode, handle, code::INVALID_HANDLE);
                };
                if let Some(code) = a.refuse {
                    return refuse(end, opcode, handle, code);
                }
                if offset > a.value.len() {
                    return refuse(end, opcode, handle, code::INVALID_OFFSET);
                }
                let part = &a.value[offset..];
                let part = &part[..part.len().min(mtu - 1)];
                let mut out = vec![response_to(opcode)];
                out.extend_from_slice(part);
                send(end, &out).expect("sent");
            }
            op::WRITE_REQ => {
                let handle = u16_of(1);
                let Some(a) =
                    table.attributes.iter_mut().find(|a| a.handle == handle)
                else {
                    return refuse(end, opcode, handle, code::INVALID_HANDLE);
                };
                if let Some(code) = a.refuse {
                    return refuse(end, opcode, handle, code);
                }
                a.value = packet[3..].to_vec();
                seen.lock()
                    .expect("seen")
                    .written
                    .push((handle, packet[3..].to_vec()));
                send(end, &[op::WRITE_RSP]).expect("sent");
            }
            // What tcspecial answers the server's own requests with.
            op::ERROR | op::MTU_RSP | op::CONFIRMATION => {
                seen.lock().expect("seen").answers.push(packet.to_vec());
            }
            _ => refuse(end, opcode, 0, code::REQUEST_NOT_SUPPORTED),
        }
    }

    /// The service every test uses: a 128-bit UUID, as a vendor's is.
    pub const SERVICE: Uuid = Uuid([
        0x6e, 0x40, 0x00, 0x01, 0xb5, 0xa3, 0xf3, 0x93, 0xe0, 0xa9, 0xe5, 0x0e,
        0x24, 0xdc, 0xca, 0x9e,
    ]);

    /// The characteristic every test reads: the Temperature
    /// Measurement's 16-bit UUID.
    pub const READING: Uuid = Uuid::short(0x2a1c);

    /// What a test wants, reading by default.
    ///
    /// # Returns
    ///
    /// The reading characteristic of the service, read, duplicates
    /// refused.
    fn wanted() -> Wanted {
        Wanted {
            service: SERVICE,
            characteristic: READING,
            duplicates: Duplicates::Refuse,
            read: true,
            notify: false,
            write: false,
        }
    }

    /// A table of one service with one characteristic.
    ///
    /// # Arguments
    ///
    /// * `properties` - The characteristic's properties.
    /// * `value`      - Its value.
    ///
    /// # Returns
    ///
    /// The table.
    fn one(properties: u8, value: &[u8]) -> Table {
        Table::default()
            .service(Uuid::short(0x1800))
            .characteristic(Uuid::short(0x2a00), property::READ, b"name")
            .service(SERVICE)
            .characteristic(Uuid::short(0x2a19), property::READ, &[99])
            .characteristic(READING, properties, value)
            .characteristic(Uuid::short(0x2a1d), property::READ, &[1])
    }

    #[test]
    fn a_uuid_is_written_and_sent_as_the_specification_says() {
        assert_eq!(Uuid::short(0x2a1c).to_string(), "2a1c");
        assert_eq!(SERVICE.to_string(), "6e400001-b5a3-f393-e0a9-e50e24dcca9e");
        let mut sent = [0u8; 16];
        assert_eq!(READING.to_sent(&mut sent), 2);
        assert_eq!(&sent[..2], &[0x1c, 0x2a]);
        assert_eq!(SERVICE.to_sent(&mut sent), 16);
        assert_eq!(sent[0], 0x9e);
        assert_eq!(sent[15], 0x6e);
        assert_eq!(Uuid::from_sent(&sent), Some(SERVICE));
        // The 128-bit spelling of a 16-bit UUID is the same UUID.
        let mut long = [0u8; 16];
        for (to, from) in long.iter_mut().zip(READING.0.iter().rev()) {
            *to = *from;
        }
        assert_eq!(Uuid::from_sent(&long), Some(READING));
        assert_eq!(Uuid::from_sent(&[1, 2, 3]), None);
    }

    #[test]
    fn a_value_is_found_and_read() {
        let (client, _server) = serve(one(property::READ, b"21.5 C"), 517);
        let att = Att::open(client, &wanted()).expect("opened");
        assert_eq!(att.mtu(), 517);
        let mut into = [0u8; MOST_VALUE];
        assert_eq!(att.take(&mut into).expect("read"), Taken::Bytes(6));
        assert_eq!(&into[..6], b"21.5 C");
    }

    #[test]
    fn a_value_longer_than_a_packet_is_read_in_pieces() {
        let long: Vec<u8> = (0..300u16).map(|i| i as u8).collect();
        let (client, _server) = serve(one(property::READ, &long), 23);
        let att = Att::open(client, &wanted()).expect("opened");
        assert_eq!(att.mtu(), 23);
        let mut into = [0u8; MOST_VALUE];
        assert_eq!(att.take(&mut into).expect("read"), Taken::Bytes(300));
        assert_eq!(&into[..300], &long[..]);
        // And one exactly as long as a packet allows, which a sensor ends
        // with an error.
        let (client, _server) = serve(one(property::READ, &long[..22]), 23);
        let att = Att::open(client, &wanted()).expect("opened");
        assert_eq!(att.take(&mut into).expect("read"), Taken::Bytes(22));
    }

    #[test]
    fn a_notified_value_is_taken_as_it_arrives() {
        let (client, server) =
            serve(one(property::NOTIFY | property::READ, &[0]), 517);
        let att = Att::open(
            client,
            &Wanted {
                notify: true,
                read: false,
                ..wanted()
            },
        )
        .expect("opened");
        let value = att.value_handle();
        let written = server.seen.lock().expect("seen").written.clone();
        assert_eq!(written, vec![(value + 1, vec![1, 0])]);
        let mut into = [0u8; MOST_VALUE];
        assert_eq!(att.take(&mut into).expect("taken"), Taken::Nothing);
        let h = value.to_le_bytes();
        send(&server.end, &[op::NOTIFICATION, h[0], h[1], 1, 2]).expect("sent");
        send(&server.end, &[op::NOTIFICATION, h[0], h[1], 3, 4, 5])
            .expect("sent");
        let mut set = [Watch::new(att.source(), Ready::READ)];
        wait(&mut set, None).expect("waited");
        // The newest of what has arrived.
        assert_eq!(att.take(&mut into).expect("taken"), Taken::Bytes(3));
        assert_eq!(&into[..3], &[3, 4, 5]);
    }

    #[test]
    fn a_value_is_written_and_its_answer_taken_later() {
        let (client, server) =
            serve(one(property::READ | property::WRITE, b"off"), 517);
        let att = Att::open(
            client,
            &Wanted {
                write: true,
                ..wanted()
            },
        )
        .expect("opened");
        assert_eq!(att.write(b"on").expect("written"), Sent::Sent);
        // The read takes the write's answer first, and reads what was
        // written.
        let mut into = [0u8; MOST_VALUE];
        assert_eq!(att.take(&mut into).expect("read"), Taken::Bytes(2));
        assert_eq!(&into[..2], b"on");
        assert_eq!(
            server.seen.lock().expect("seen").written,
            vec![(att.value_handle(), b"on".to_vec())]
        );
        let too_long = [0u8; 600];
        assert!(matches!(
            att.write(&too_long),
            Err(Error::TooLong { most: 514 })
        ));
    }

    #[test]
    fn a_write_while_the_last_is_unanswered_is_not_sent() {
        let (client, server) =
            serve(one(property::READ | property::WRITE, b"0"), 517);
        let att = Att::open(
            client,
            &Wanted {
                write: true,
                ..wanted()
            },
        )
        .expect("opened");
        // Held, so that the server, which records a write before it
        // answers, cannot answer before the second write is tried.
        let seen = server.seen.lock().expect("seen");
        assert_eq!(att.write(b"1").expect("written"), Sent::Sent);
        assert_eq!(att.write(b"2").expect("not written"), Sent::Busy);
        drop(seen);
        let mut into = [0u8; MOST_VALUE];
        att.take(&mut into).expect("read");
        assert_eq!(&into[..1], b"1");
    }

    #[test]
    fn a_refused_write_is_said_by_the_next() {
        let (client, _server) = serve(
            one(property::READ | property::WRITE, b"0")
                .refusing(READING, code::WRITE_NOT_PERMITTED),
            517,
        );
        let att = Att::open(
            client,
            &Wanted {
                write: true,
                read: false,
                ..wanted()
            },
        )
        .expect("opened");
        assert_eq!(att.write(b"1").expect("sent"), Sent::Sent);
        let mut set = [Watch::new(att.source(), Ready::READ)];
        wait(&mut set, None).expect("waited");
        let said = att.write(b"2").expect_err("refused").to_string();
        assert!(said.contains("Write Not Permitted"), "{said}");
    }

    #[test]
    fn what_is_not_there_or_not_allowed_is_refused_and_said() {
        let said = |table: Table, wanted: Wanted| {
            let (client, _server) = serve(table, 517);
            match Att::open(client, &wanted) {
                Err(e) => e.to_string(),
                Ok(_) => panic!("opened"),
            }
        };
        let none =
            said(Table::default().service(Uuid::short(0x1800)), wanted());
        assert_eq!(none, "the sensor has no such service");
        let lacking = Table::default().service(SERVICE).characteristic(
            Uuid::short(0x2a19),
            property::READ,
            &[1],
        );
        assert_eq!(
            said(lacking, wanted()),
            "the service has no such characteristic"
        );
        let unreadable = said(
            one(property::NOTIFY, &[1]),
            Wanted {
                write: true,
                ..wanted()
            },
        );
        assert!(unreadable.contains("does not allow Read"), "{unreadable}");
        let paired = one(property::READ, &[1])
            .refusing(READING, code::INSUFFICIENT_ENCRYPTION);
        let (client, _server) = serve(paired, 517);
        let att = Att::open(client, &wanted()).expect("opened");
        let mut into = [0u8; MOST_VALUE];
        let e = att.take(&mut into).expect_err("refused");
        assert!(e.wants_pairing());
        assert!(e.to_string().contains("paired"), "{e}");
    }

    #[test]
    fn a_uuid_that_names_two_is_refused_unless_the_first_is_asked_for() {
        let twice = Table::default()
            .service(SERVICE)
            .characteristic(READING, property::READ, b"a")
            .characteristic(READING, property::READ, b"b");
        let (client, _server) = serve(twice.clone(), 517);
        let said = match Att::open(client, &wanted()) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("opened"),
        };
        assert_eq!(
            said,
            "the service has 2 characteristics of this UUID, with values \
             at 0x0003, 0x0005: give duplicate_uuid: first to take the first"
        );
        let (client, _server) = serve(twice, 517);
        let att = Att::open(
            client,
            &Wanted {
                duplicates: Duplicates::First,
                ..wanted()
            },
        )
        .expect("opened");
        let mut into = [0u8; MOST_VALUE];
        att.take(&mut into).expect("read");
        assert_eq!(&into[..1], b"a");

        let services = Table::default()
            .service(SERVICE)
            .characteristic(READING, property::READ, b"a")
            .service(SERVICE)
            .characteristic(READING, property::READ, b"b");
        let (client, _server) = serve(services, 517);
        let said = match Att::open(client, &wanted()) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("opened"),
        };
        assert!(said.starts_with("the sensor has 2 services"), "{said}");
    }

    #[test]
    fn the_sensors_own_requests_are_answered() {
        let (client, server) = serve(one(property::READ, b"x"), 517);
        let att = Att::open(client, &wanted()).expect("opened");
        // The server asks tcspecial for its services, then indicates.
        send(
            &server.end,
            &[op::READ_BY_GROUP_REQ, 1, 0, 0xff, 0xff, 0, 0x28],
        )
        .expect("sent");
        send(&server.end, &[op::INDICATION, 3, 0, 7]).expect("sent");
        let mut into = [0u8; MOST_VALUE];
        att.take(&mut into).expect("read");
        assert_eq!(&into[..1], b"x");
        // Closed, so that the server takes all that was sent it and ends.
        drop(att);
        let answers = server.finish().answers;
        assert!(
            answers.contains(&vec![
                op::ERROR,
                op::READ_BY_GROUP_REQ,
                1,
                0,
                code::ATTRIBUTE_NOT_FOUND
            ]),
            "{answers:?}"
        );
        assert!(answers.contains(&vec![op::CONFIRMATION]), "{answers:?}");
    }

    #[test]
    fn a_closed_connection_is_said_to_be_lost() {
        let (client, server) = serve(one(property::READ, b"x"), 517);
        let att = Att::open(client, &wanted()).expect("opened");
        drop(server);
        let mut into = [0u8; MOST_VALUE];
        assert!(matches!(att.take(&mut into), Err(Error::Disconnected)));
    }

    #[test]
    fn every_error_code_has_a_name() {
        for code in 0..=255u8 {
            assert!(!code_name(code).is_empty());
        }
        assert_eq!(code_name(code::READ_NOT_PERMITTED), "Read Not Permitted");
    }
}
