//! A USB device's endpoints, reached through usbfs, `/dev/bus/usb/BBB/DDD`.
//!
//! What a node does with a device -- which device it wants, how many bytes
//! a reading may be -- is the node's. This is the kernel's part alone:
//! finding a device by its vendor and product IDs, and its serial number,
//! in `/sys`; reading its descriptors for the interface an endpoint is on
//! and the kind of transfer it takes; claiming that interface; and moving
//! bytes through it, one transfer in each direction at a time. Linux alone.
//!
//! Transfers are asynchronous, as usbfs gives them (`USBDEVFS_SUBMITURB`),
//! so that nothing waits in a system call for a device to answer. Each
//! direction has one transfer, made when the device is opened with a
//! buffer of its own and reused, so that moving bytes allocates nothing.
//! The IN transfer is always outstanding: it is given back to the device
//! as soon as what it brought is taken. usbfs says a transfer has finished
//! by making its descriptor writable, which is not what a reader waits
//! for, so [`Usb`] keeps an epoll instance watching for that, which is
//! readable when it is: see [`Usb::source`].
//!
//! A reader and a writer share one [`Usb`], behind an `Arc`: usbfs hands
//! back whichever transfer finished, whoever asks, so the two directions'
//! transfers are kept together, behind one lock.
//!
//! Only bulk and interrupt endpoints, on an interface's first alternate
//! setting. Control and isochronous transfers are not supported.

use std::fs::{File, OpenOptions};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::linux::ioctl::{ioc, IOC_READ, IOC_WRITE};

/// `USBDEVFS_URB_TYPE_INTERRUPT`.
const URB_TYPE_INTERRUPT: u8 = 1;
/// `USBDEVFS_URB_TYPE_BULK`.
const URB_TYPE_BULK: u8 = 3;
/// `USBDEVFS_MAXDRIVERNAME`.
const MAX_DRIVER_NAME: usize = 255;

/// `struct usbdevfs_urb`, without the isochronous packets this never asks
/// for.
#[repr(C)]
#[derive(Debug)]
struct RawUrb {
    /// The kind of transfer: `URB_TYPE_*`.
    type_: u8,
    /// The endpoint's address.
    endpoint: u8,
    /// How it ended: nought, or a negative errno.
    status: i32,
    /// Flags.
    flags: u32,
    /// The bytes sent, or the room for the bytes received.
    buffer: *mut u8,
    /// How many bytes `buffer` is.
    buffer_length: i32,
    /// How many were moved.
    actual_length: i32,
    /// For an isochronous transfer.
    start_frame: i32,
    /// Isochronous packets, or a bulk stream.
    number_of_packets: i32,
    /// Isochronous errors.
    error_count: i32,
    /// A signal to be sent when it finishes: nought, none.
    signr: u32,
    /// The caller's own.
    usercontext: *mut libc::c_void,
}

/// `struct usbdevfs_getdriver`.
#[repr(C)]
struct RawGetDriver {
    /// The interface asked about.
    interface: u32,
    /// The driver bound to it, nul-terminated.
    driver: [u8; MAX_DRIVER_NAME + 1],
}

// The kernel's layouts on a 64-bit machine, whose sizes the request
// numbers carry.
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<RawUrb>() == 56);
    assert!(std::mem::size_of::<RawGetDriver>() == 260);
};

/// `USBDEVFS_GETDRIVER`.
const USBDEVFS_GETDRIVER: libc::c_ulong =
    ioc(IOC_WRITE, b'U', 8, std::mem::size_of::<RawGetDriver>());
/// `USBDEVFS_SUBMITURB`.
const USBDEVFS_SUBMITURB: libc::c_ulong =
    ioc(IOC_READ, b'U', 10, std::mem::size_of::<RawUrb>());
/// `USBDEVFS_DISCARDURB`.
const USBDEVFS_DISCARDURB: libc::c_ulong = ioc(0, b'U', 11, 0);
/// `USBDEVFS_REAPURB`, which waits for a transfer to finish.
const USBDEVFS_REAPURB: libc::c_ulong = ioc(
    IOC_WRITE,
    b'U',
    12,
    std::mem::size_of::<*mut libc::c_void>(),
);
/// `USBDEVFS_REAPURBNDELAY`, which does not.
const USBDEVFS_REAPURBNDELAY: libc::c_ulong = ioc(
    IOC_WRITE,
    b'U',
    13,
    std::mem::size_of::<*mut libc::c_void>(),
);
/// `USBDEVFS_CLAIMINTERFACE`.
const USBDEVFS_CLAIMINTERFACE: libc::c_ulong =
    ioc(IOC_READ, b'U', 15, std::mem::size_of::<libc::c_uint>());
/// `USBDEVFS_RELEASEINTERFACE`.
const USBDEVFS_RELEASEINTERFACE: libc::c_ulong =
    ioc(IOC_READ, b'U', 16, std::mem::size_of::<libc::c_uint>());

/// Which device is wanted: its IDs, and its serial number where two of one
/// kind may be plugged in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// The vendor ID, `idVendor`.
    pub vendor: u16,
    /// The product ID, `idProduct`.
    pub product: u16,
    /// The serial number, where one is given.
    pub serial: Option<String>,
}

/// A device that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Its usbfs node, `/dev/bus/usb/BBB/DDD`.
    pub path: PathBuf,
    /// Its directory under `/sys`, links followed: where it sits says
    /// which host controller it is on.
    pub sys: PathBuf,
}

/// Why no one device was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotFound {
    /// No device is plugged in that matches.
    None,
    /// More than one does, with no serial number to choose between them;
    /// each one's serial number, where it has one.
    Several(Vec<Option<String>>),
    /// `/sys` could not be read.
    Unreadable(String),
}

/// Finds the device wanted.
///
/// # Arguments
///
/// * `sys`    - Where `/sys` is: `/sys`, or a copy for a test.
/// * `wanted` - The device.
///
/// # Returns
///
/// It.
///
/// # Errors
///
/// [`NotFound`], saying why no one device was found.
pub fn find(sys: &Path, wanted: &Wanted) -> Result<Found, NotFound> {
    let devices = sys.join("bus/usb/devices");
    let entries = std::fs::read_dir(&devices).map_err(|e| {
        NotFound::Unreadable(format!("{}: {e}", devices.display()))
    })?;
    let mut matched: Vec<(PathBuf, Option<String>)> = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let id = |name: &str| {
            line(&dir.join(name))
                .and_then(|text| u16::from_str_radix(&text, 16).ok())
        };
        // An interface's directory has no IDs of its own.
        if id("idVendor") != Some(wanted.vendor)
            || id("idProduct") != Some(wanted.product)
        {
            continue;
        }
        let serial = line(&dir.join("serial"));
        if wanted.serial.is_some() && serial != wanted.serial {
            continue;
        }
        matched.push((dir, serial));
    }
    match matched.len() {
        0 => Err(NotFound::None),
        1 => {
            let (dir, _) = matched.remove(0);
            let number = |name: &str| {
                line(&dir.join(name)).and_then(|text| text.parse::<u32>().ok())
            };
            let (Some(bus), Some(device)) =
                (number("busnum"), number("devnum"))
            else {
                return Err(NotFound::Unreadable(format!(
                    "{} gives no busnum or devnum",
                    dir.display()
                )));
            };
            Ok(Found {
                path: PathBuf::from(format!(
                    "/dev/bus/usb/{bus:03}/{device:03}"
                )),
                sys: std::fs::canonicalize(&dir).unwrap_or(dir),
            })
        }
        _ => Err(NotFound::Several(
            matched.into_iter().map(|(_, serial)| serial).collect(),
        )),
    }
}

/// The kind of transfer an endpoint takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Bulk: as much as there is, when the bus has room.
    Bulk,
    /// Interrupt: a little, at the interval the device states.
    Interrupt,
    /// Control or isochronous, which are not supported.
    Other,
}

/// An endpoint, as the device's descriptors give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    /// Its address: the high bit set for IN.
    pub address: u8,
    /// The interface it is on.
    pub interface: u8,
    /// The kind of transfer it takes.
    pub kind: Kind,
    /// The most one packet of it carries.
    pub max_packet: u16,
}

/// Finds an endpoint among a device's descriptors.
///
/// # Arguments
///
/// * `descriptors` - What reading the usbfs node gives: the device's
///                   descriptor, then each configuration's whole.
/// * `active`      - The configuration in use, `bConfigurationValue`.
/// * `address`     - The endpoint's address.
///
/// # Returns
///
/// The endpoint, from an interface's first alternate setting in the
/// configuration in use, or `None` where it has none of that address.
pub fn endpoint_of(
    descriptors: &[u8],
    active: u8,
    address: u8,
) -> Option<Endpoint> {
    // The device's own descriptor comes first, its length in its first
    // byte; each configuration's descriptors follow, each one's total
    // length in its own header.
    let mut at = usize::from(*descriptors.first()?);
    while at + 4 <= descriptors.len() {
        let total = usize::from(u16::from_le_bytes([
            descriptors[at + 2],
            descriptors[at + 3],
        ]));
        if total < 4 {
            return None;
        }
        let config =
            descriptors.get(at..(at + total).min(descriptors.len()))?;
        if config.get(5) == Some(&active) {
            return endpoint_in(config, address);
        }
        at += total;
    }
    None
}

/// Finds an endpoint in one configuration's descriptors.
///
/// # Arguments
///
/// * `config`  - The configuration's descriptors, its own first.
/// * `address` - The endpoint's address.
///
/// # Returns
///
/// The endpoint, from an interface's first alternate setting, or `None`.
fn endpoint_in(config: &[u8], address: u8) -> Option<Endpoint> {
    const INTERFACE: u8 = 4;
    const ENDPOINT: u8 = 5;
    let mut interface: Option<(u8, u8)> = None;
    let mut at = 0;
    while at + 2 <= config.len() {
        let length = usize::from(config[at]);
        if length < 2 || at + length > config.len() {
            return None;
        }
        let descriptor = &config[at..at + length];
        match descriptor[1] {
            INTERFACE if length >= 4 => {
                interface = Some((descriptor[2], descriptor[3]));
            }
            ENDPOINT if length >= 7 && descriptor[2] == address => {
                if let Some((number, 0)) = interface {
                    return Some(Endpoint {
                        address,
                        interface: number,
                        kind: match descriptor[3] & 0x03 {
                            2 => Kind::Bulk,
                            3 => Kind::Interrupt,
                            _ => Kind::Other,
                        },
                        max_packet: u16::from_le_bytes([
                            descriptor[4],
                            descriptor[5],
                        ]) & 0x07ff,
                    });
                }
            }
            _ => {}
        }
        at += length;
    }
    None
}

/// One direction's transfer, with its buffer, made once and reused.
///
/// Holds raw pointers, which would make it neither `Send` nor `Sync`: it
/// is both, by the impls below, because the pointers are to its own boxed
/// buffer, which it owns and which is reached only through the `Mutex` in
/// [`Usb`], and the kernel writes into the buffer only while the transfer
/// is outstanding, which `Usb`'s `Drop` ends before the buffer is freed.
#[derive(Debug)]
struct Transfer {
    /// The request, boxed so that the address the kernel is given stays
    /// put.
    urb: Box<RawUrb>,
    /// Its buffer, boxed for the same reason.
    buffer: Box<[u8]>,
    /// Whether the kernel has it.
    outstanding: bool,
    /// Whether it has finished and not yet been looked at.
    finished: bool,
}

// SAFETY: see `Transfer`.
unsafe impl Send for Transfer {}
// SAFETY: see `Transfer`.
unsafe impl Sync for Transfer {}

impl Transfer {
    /// A transfer for an endpoint, with a buffer of its own.
    ///
    /// # Arguments
    ///
    /// * `endpoint` - The endpoint.
    /// * `size`     - How many bytes its buffer is.
    ///
    /// # Returns
    ///
    /// It, not yet submitted.
    fn of(endpoint: &Endpoint, size: usize) -> Transfer {
        let mut buffer = vec![0u8; size].into_boxed_slice();
        let urb = Box::new(RawUrb {
            type_: match endpoint.kind {
                Kind::Interrupt => URB_TYPE_INTERRUPT,
                _ => URB_TYPE_BULK,
            },
            endpoint: endpoint.address,
            status: 0,
            flags: 0,
            buffer: buffer.as_mut_ptr(),
            buffer_length: size as i32,
            actual_length: 0,
            start_frame: 0,
            number_of_packets: 0,
            error_count: 0,
            signr: 0,
            usercontext: std::ptr::null_mut(),
        });
        Transfer {
            urb,
            buffer,
            outstanding: false,
            finished: false,
        }
    }

    /// Where the kernel is told the request is.
    fn address(&mut self) -> *mut RawUrb {
        &mut *self.urb
    }
}

/// The two directions' transfers.
#[derive(Debug)]
struct Transfers {
    /// The IN transfer, where there is an IN endpoint.
    into: Option<Transfer>,
    /// The OUT transfer, where there is an OUT endpoint.
    out: Option<Transfer>,
}

/// What a reading brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// Nothing has come since the last.
    Nothing,
    /// This many bytes.
    Bytes(usize),
}

/// What a transfer's failure commonly means, for a message to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The last OUT transfer is still outstanding: `EBUSY`.
    Busy,
    /// The device has been unplugged: `ENODEV` or `ESHUTDOWN`.
    Unplugged,
    /// The device stalled the endpoint, refusing what was asked: `EPIPE`.
    Stalled,
    /// More came, or was to go, than the transfer holds: `EOVERFLOW` or
    /// `EMSGSIZE`.
    TooLong,
    /// There is no USB endpoint for this direction: `ENOTCONN`.
    NoEndpoint,
    /// Anything else.
    Other,
}

impl Failure {
    /// What a failure of [`Usb::take`] or [`Usb::send`] means.
    ///
    /// # Arguments
    ///
    /// * `e` - The failure.
    ///
    /// # Returns
    ///
    /// Its meaning.
    pub fn of(e: &std::io::Error) -> Failure {
        match e.raw_os_error() {
            Some(libc::EBUSY) => Failure::Busy,
            Some(libc::ENODEV) | Some(libc::ESHUTDOWN) => Failure::Unplugged,
            Some(libc::EPIPE) => Failure::Stalled,
            Some(libc::EOVERFLOW) | Some(libc::EMSGSIZE) => Failure::TooLong,
            Some(libc::ENOTCONN) => Failure::NoEndpoint,
            _ => Failure::Other,
        }
    }
}

/// A device, its interfaces claimed, open for transfers.
#[derive(Debug)]
pub struct Usb {
    /// The usbfs node.
    file: File,
    /// An epoll instance watching `file` for a finished transfer: readable
    /// when one has.
    ready: OwnedFd,
    /// The interfaces claimed, released when this is dropped.
    claimed: Vec<u32>,
    /// The two transfers.
    transfers: Mutex<Transfers>,
}

/// Why a device could not be opened for transfers.
#[derive(Debug)]
pub enum OpenError {
    /// The system said no.
    Io(std::io::Error),
    /// It has no endpoint of this address on an interface's first setting.
    NoEndpoint(u8),
    /// The endpoint takes control or isochronous transfers.
    NotBulkOrInterrupt(u8),
    /// A kernel driver has the interface, named.
    Driven { interface: u8, driver: String },
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Io(e) => write!(f, "{e}"),
            OpenError::NoEndpoint(address) => write!(
                f,
                "it has no endpoint 0x{address:02x} in the configuration in \
                 use"
            ),
            OpenError::NotBulkOrInterrupt(address) => write!(
                f,
                "its endpoint 0x{address:02x} is neither bulk nor interrupt"
            ),
            OpenError::Driven { interface, driver } => write!(
                f,
                "its interface {interface} is held by the kernel's driver \
                 {driver}"
            ),
        }
    }
}

impl From<std::io::Error> for OpenError {
    fn from(e: std::io::Error) -> OpenError {
        OpenError::Io(e)
    }
}

impl Usb {
    /// Opens a device, claims the interfaces its endpoints are on, makes a
    /// transfer for each, and gives the IN one to the device.
    ///
    /// # Arguments
    ///
    /// * `found`       - The device.
    /// * `into`        - Its IN endpoint's address, where it is read.
    /// * `out`         - Its OUT endpoint's address, where it is written.
    /// * `read_bytes`  - The most one IN transfer brings.
    /// * `write_bytes` - The most one OUT transfer sends.
    ///
    /// # Returns
    ///
    /// The device, open.
    ///
    /// # Errors
    ///
    /// [`OpenError`]: the system's answer, an endpoint it has not or that
    /// is not bulk or interrupt, or an interface a kernel driver holds,
    /// which is not taken from it.
    pub fn open(
        found: &Found,
        into: Option<u8>,
        out: Option<u8>,
        read_bytes: usize,
        write_bytes: usize,
    ) -> Result<Usb, OpenError> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_CLOEXEC)
            .open(&found.path)?;
        let mut descriptors = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut descriptors)?;
        let active = line(&found.sys.join("bConfigurationValue"))
            .and_then(|text| text.parse::<u8>().ok())
            .unwrap_or(1);
        let endpoint = |address: u8| -> Result<Endpoint, OpenError> {
            let endpoint = endpoint_of(&descriptors, active, address)
                .ok_or(OpenError::NoEndpoint(address))?;
            if endpoint.kind == Kind::Other {
                return Err(OpenError::NotBulkOrInterrupt(address));
            }
            Ok(endpoint)
        };
        let into = into.map(endpoint).transpose()?;
        let out = out.map(endpoint).transpose()?;

        // SAFETY: a new epoll instance, owned at once.
        let ready = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        if ready < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: the descriptor was just made and is owned only here.
        let ready = unsafe { OwnedFd::from_raw_fd(ready) };
        let mut watch = libc::epoll_event {
            events: libc::EPOLLOUT as u32,
            u64: 0,
        };
        // SAFETY: both descriptors are open, and the event lives across
        // the call.
        if unsafe {
            libc::epoll_ctl(
                ready.as_raw_fd(),
                libc::EPOLL_CTL_ADD,
                file.as_raw_fd(),
                &mut watch,
            )
        } < 0
        {
            return Err(std::io::Error::last_os_error().into());
        }

        let mut usb = Usb {
            file,
            ready,
            claimed: Vec::new(),
            transfers: Mutex::new(Transfers {
                into: into.as_ref().map(|e| Transfer::of(e, read_bytes)),
                out: out.as_ref().map(|e| Transfer::of(e, write_bytes)),
            }),
        };
        for endpoint in into.iter().chain(out.iter()) {
            let number = u32::from(endpoint.interface);
            if usb.claimed.contains(&number) {
                continue;
            }
            if let Some(driver) = usb.driver_of(number)? {
                return Err(OpenError::Driven {
                    interface: endpoint.interface,
                    driver,
                });
            }
            let mut asked = number as libc::c_uint;
            ask(&usb.file, USBDEVFS_CLAIMINTERFACE, &mut asked)?;
            usb.claimed.push(number);
        }
        {
            let mut transfers = usb.lock();
            if let Some(transfer) = transfers.into.as_mut() {
                submit(&usb.file, transfer)?;
            }
        }
        Ok(usb)
    }

    /// The kernel driver bound to an interface, if any.
    ///
    /// # Arguments
    ///
    /// * `interface` - The interface's number.
    ///
    /// # Returns
    ///
    /// The driver's name, or `None` where no driver has it.
    ///
    /// # Errors
    ///
    /// What the system said, but that no driver has it.
    fn driver_of(&self, interface: u32) -> std::io::Result<Option<String>> {
        let mut asked = RawGetDriver {
            interface,
            driver: [0; MAX_DRIVER_NAME + 1],
        };
        match ask(&self.file, USBDEVFS_GETDRIVER, &mut asked) {
            Ok(()) => {
                let end = asked
                    .driver
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(asked.driver.len());
                Ok(Some(
                    String::from_utf8_lossy(&asked.driver[..end]).into_owned(),
                ))
            }
            Err(e) if e.raw_os_error() == Some(libc::ENODATA) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The transfers, the lock taken; one poisoned by a panic is taken all
    /// the same, the transfers holding nothing a panic could leave half
    /// made.
    fn lock(&self) -> std::sync::MutexGuard<'_, Transfers> {
        self.transfers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes what the IN transfer brought, if it has finished, and gives it
    /// back to the device.
    ///
    /// # Arguments
    ///
    /// * `into` - Where the bytes go.
    ///
    /// # Returns
    ///
    /// What it brought, or that nothing has come.
    ///
    /// # Errors
    ///
    /// The transfer's failure, as an errno: `ENODEV` for a device unplugged,
    /// `EPIPE` for an endpoint the device stalled; `EMSGSIZE` for more than
    /// `into` holds; `ENOTCONN` where there is no IN endpoint.
    pub fn take(&self, into: &mut [u8]) -> std::io::Result<Taken> {
        let mut transfers = self.lock();
        reap_all(&self.file, &mut transfers)?;
        let Some(transfer) = transfers.into.as_mut() else {
            return Err(std::io::Error::from_raw_os_error(libc::ENOTCONN));
        };
        if !transfer.finished {
            return Ok(Taken::Nothing);
        }
        transfer.finished = false;
        let status = transfer.urb.status;
        let got = transfer.urb.actual_length.max(0) as usize;
        let copied = if status != 0 {
            Err(std::io::Error::from_raw_os_error(-status))
        } else if got > into.len() {
            Err(std::io::Error::from_raw_os_error(libc::EMSGSIZE))
        } else {
            into[..got].copy_from_slice(&transfer.buffer[..got]);
            Ok(Taken::Bytes(got))
        };
        // Given back whatever came of it, unless the device has gone: a
        // stall is the device's to clear, and is said by the next one too.
        if status != -libc::ENODEV && status != -libc::ESHUTDOWN {
            submit(&self.file, transfer)?;
        }
        copied
    }

    /// Sends bytes through the OUT transfer.
    ///
    /// # Arguments
    ///
    /// * `data` - The bytes.
    ///
    /// # Errors
    ///
    /// `EBUSY` while the last is still outstanding; `EMSGSIZE` for more
    /// than its buffer holds; the last one's failure, as an errno; or the
    /// system's answer. `ENOTCONN` where there is no OUT endpoint.
    pub fn send(&self, data: &[u8]) -> std::io::Result<()> {
        let mut transfers = self.lock();
        reap_all(&self.file, &mut transfers)?;
        let Some(transfer) = transfers.out.as_mut() else {
            return Err(std::io::Error::from_raw_os_error(libc::ENOTCONN));
        };
        if transfer.outstanding {
            return Err(std::io::Error::from_raw_os_error(libc::EBUSY));
        }
        let failed = transfer.finished && transfer.urb.status != 0;
        let status = transfer.urb.status;
        transfer.finished = false;
        if failed {
            transfer.urb.status = 0;
            return Err(std::io::Error::from_raw_os_error(-status));
        }
        if data.len() > transfer.buffer.len() {
            return Err(std::io::Error::from_raw_os_error(libc::EMSGSIZE));
        }
        transfer.buffer[..data.len()].copy_from_slice(data);
        transfer.urb.buffer_length = data.len() as i32;
        submit(&self.file, transfer)
    }

    /// What is waited on for a finished transfer: readable when one has,
    /// and when the device is unplugged.
    ///
    /// # Returns
    ///
    /// The descriptor, valid while this lives.
    pub fn source(&self) -> RawFd {
        self.ready.as_raw_fd()
    }
}

impl Drop for Usb {
    /// Takes back every outstanding transfer, waiting for the kernel to let
    /// go of each, before the buffers are freed; then releases the
    /// interfaces.
    fn drop(&mut self) {
        let transfers =
            self.transfers.get_mut().unwrap_or_else(|e| e.into_inner());
        for transfer in [transfers.into.as_mut(), transfers.out.as_mut()]
            .into_iter()
            .flatten()
        {
            if !transfer.outstanding {
                continue;
            }
            let address = transfer.address();
            // SAFETY: the request is this one's own, outstanding.
            unsafe {
                libc::ioctl(
                    self.file.as_raw_fd(),
                    USBDEVFS_DISCARDURB,
                    address,
                );
            }
        }
        // Each discarded one finishes, and is reaped, waiting: the kernel
        // has let go of its buffer only once it is.
        while [transfers.into.as_ref(), transfers.out.as_ref()]
            .into_iter()
            .flatten()
            .any(|t| t.outstanding)
        {
            let mut reaped: *mut RawUrb = std::ptr::null_mut();
            if ask(&self.file, USBDEVFS_REAPURB, &mut reaped).is_err() {
                // A device gone has killed and given back every transfer
                // already, and has none left to reap.
                break;
            }
            for transfer in [transfers.into.as_mut(), transfers.out.as_mut()]
                .into_iter()
                .flatten()
            {
                if transfer.address() == reaped {
                    transfer.outstanding = false;
                }
            }
        }
        for interface in &self.claimed {
            let mut asked = *interface as libc::c_uint;
            let _ = ask(&self.file, USBDEVFS_RELEASEINTERFACE, &mut asked);
        }
    }
}

/// Gives a transfer to the device.
///
/// # Arguments
///
/// * `file`     - The device.
/// * `transfer` - The transfer, not outstanding.
///
/// # Errors
///
/// What the system said.
fn submit(file: &File, transfer: &mut Transfer) -> std::io::Result<()> {
    transfer.urb.status = 0;
    transfer.urb.actual_length = 0;
    let address = transfer.address();
    loop {
        // SAFETY: the request and its buffer are boxed and owned by the
        // transfer, which outlives it: see `Usb`'s `Drop`.
        if unsafe { libc::ioctl(file.as_raw_fd(), USBDEVFS_SUBMITURB, address) }
            >= 0
        {
            transfer.outstanding = true;
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EINTR) {
            return Err(e);
        }
    }
}

/// Reaps every transfer that has finished, marking each.
///
/// # Arguments
///
/// * `file`      - The device.
/// * `transfers` - The transfers.
///
/// # Errors
///
/// What the system said, but that none has finished: `ENODEV` for a device
/// unplugged.
fn reap_all(file: &File, transfers: &mut Transfers) -> std::io::Result<()> {
    loop {
        let mut reaped: *mut RawUrb = std::ptr::null_mut();
        match ask(file, USBDEVFS_REAPURBNDELAY, &mut reaped) {
            Ok(()) => {
                for transfer in
                    [transfers.into.as_mut(), transfers.out.as_mut()]
                        .into_iter()
                        .flatten()
                {
                    if transfer.address() == reaped {
                        transfer.outstanding = false;
                        transfer.finished = true;
                    }
                }
            }
            Err(e) if e.raw_os_error() == Some(libc::EAGAIN) => return Ok(()),
            Err(e) => return Err(e),
        }
    }
}

/// Makes one of the requests, retrying one a signal interrupted.
///
/// # Arguments
///
/// * `file`    - The device.
/// * `request` - The request number.
/// * `asked`   - What it carries, of the size the number says.
///
/// # Errors
///
/// What the system said.
fn ask<T>(
    file: &File,
    request: libc::c_ulong,
    asked: &mut T,
) -> std::io::Result<()> {
    loop {
        // SAFETY: each request is made with what its number says it
        // carries, which lives across the call; the descriptor is open.
        if unsafe { libc::ioctl(file.as_raw_fd(), request, asked as *mut T) }
            >= 0
        {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EINTR) {
            return Err(e);
        }
    }
}

/// A file's first line, trimmed, if it can be read.
///
/// # Arguments
///
/// * `path` - The file.
///
/// # Returns
///
/// Its first line, without its end.
fn line(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(text.lines().next().unwrap_or("").trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request numbers are the kernel's, as its headers give them on
    /// a 64-bit machine.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn the_request_numbers_are_the_kernels() {
        assert_eq!(USBDEVFS_GETDRIVER, 0x4104_5508);
        assert_eq!(USBDEVFS_SUBMITURB, 0x8038_550a);
        assert_eq!(USBDEVFS_DISCARDURB, 0x0000_550b);
        assert_eq!(USBDEVFS_REAPURB, 0x4008_550c);
        assert_eq!(USBDEVFS_REAPURBNDELAY, 0x4008_550d);
        assert_eq!(USBDEVFS_CLAIMINTERFACE, 0x8004_550f);
        assert_eq!(USBDEVFS_RELEASEINTERFACE, 0x8004_5510);
    }

    /// A device's descriptors as usbfs gives them: one configuration, an
    /// interface 0 with a bulk IN and an interrupt OUT, and its alternate
    /// setting 1 with an endpoint of its own.
    ///
    /// # Returns
    ///
    /// Their bytes, the device's descriptor first.
    fn descriptors() -> Vec<u8> {
        let device = [18u8, 1, 0, 2, 0xff, 0, 0, 64, 0x34, 0x12, 0x78, 0x56]
            .into_iter()
            .chain([0u8; 6])
            .collect::<Vec<u8>>();
        let body: Vec<u8> = [
            // Interface 0, setting 0, two endpoints, vendor-specific.
            vec![9, 4, 0, 0, 2, 0xff, 0, 0, 0],
            // Bulk IN 0x81, 512 bytes.
            vec![7, 5, 0x81, 2, 0x00, 0x02, 0],
            // Interrupt OUT 0x02, 8 bytes, every 4.
            vec![7, 5, 0x02, 3, 8, 0, 4],
            // Interface 0, setting 1, one endpoint.
            vec![9, 4, 0, 1, 1, 0xff, 0, 0, 0],
            vec![7, 5, 0x83, 2, 0x00, 0x02, 0],
        ]
        .concat();
        let total = (9 + body.len()) as u16;
        let config = [
            vec![9, 2],
            total.to_le_bytes().to_vec(),
            vec![1, 1, 0, 0x80, 50],
            body,
        ]
        .concat();
        [device, config].concat()
    }

    /// An endpoint is found with its interface, its kind and its packet
    /// size; one on an alternate setting is not, nor one in a
    /// configuration not in use.
    #[test]
    fn an_endpoint_is_found_in_the_descriptors() {
        let all = descriptors();
        assert_eq!(
            endpoint_of(&all, 1, 0x81),
            Some(Endpoint {
                address: 0x81,
                interface: 0,
                kind: Kind::Bulk,
                max_packet: 512
            })
        );
        assert_eq!(
            endpoint_of(&all, 1, 0x02).map(|e| e.kind),
            Some(Kind::Interrupt)
        );
        assert_eq!(endpoint_of(&all, 1, 0x83), None, "alternate setting");
        assert_eq!(endpoint_of(&all, 1, 0x84), None, "no such endpoint");
        assert_eq!(endpoint_of(&all, 2, 0x81), None, "no such configuration");
        // Cut short, as a broken device might give them.
        assert_eq!(endpoint_of(&all[..30], 1, 0x81), None);
        assert_eq!(endpoint_of(&[], 1, 0x81), None);
    }

    /// A device is found by its IDs, and by its serial number where two
    /// match; two with none to tell them apart are said to be several.
    #[test]
    fn a_device_is_found_by_its_ids_and_serial() {
        let sys = std::env::temp_dir()
            .join(format!("tcsos-usbfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sys);
        let make = |name: &str,
                    ids: (&str, &str),
                    serial: Option<&str>,
                    bus: u32,
                    dev: u32| {
            let dir = sys.join("bus/usb/devices").join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("idVendor"), format!("{}\n", ids.0))
                .unwrap();
            std::fs::write(dir.join("idProduct"), format!("{}\n", ids.1))
                .unwrap();
            if let Some(serial) = serial {
                std::fs::write(dir.join("serial"), format!("{serial}\n"))
                    .unwrap();
            }
            std::fs::write(dir.join("busnum"), format!("{bus}\n")).unwrap();
            std::fs::write(dir.join("devnum"), format!("{dev}\n")).unwrap();
        };
        make("1-1", ("1234", "5678"), Some("A"), 1, 2);
        make("1-2", ("1234", "5678"), Some("B"), 1, 3);
        make("2-1", ("abcd", "0001"), None, 2, 4);
        // An interface's directory, with no IDs.
        std::fs::create_dir_all(sys.join("bus/usb/devices/1-1:1.0")).unwrap();

        let wanted = |vendor, product, serial: Option<&str>| Wanted {
            vendor,
            product,
            serial: serial.map(str::to_string),
        };
        let found = find(&sys, &wanted(0x1234, 0x5678, Some("B"))).expect("B");
        assert_eq!(found.path, PathBuf::from("/dev/bus/usb/001/003"));
        assert_eq!(
            find(&sys, &wanted(0xabcd, 0x0001, None)).map(|f| f.path),
            Ok(PathBuf::from("/dev/bus/usb/002/004"))
        );
        assert!(matches!(
            find(&sys, &wanted(0x1234, 0x5678, None)),
            Err(NotFound::Several(serials)) if serials.len() == 2
        ));
        assert_eq!(
            find(&sys, &wanted(0x1234, 0x5678, Some("C"))),
            Err(NotFound::None)
        );
        assert_eq!(
            find(&sys, &wanted(0x1234, 0x9999, None)),
            Err(NotFound::None)
        );
        let _ = std::fs::remove_dir_all(&sys);
    }
}
