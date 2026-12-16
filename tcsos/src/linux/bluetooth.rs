//! A Bluetooth Low Energy connection to a sensor, through the kernel's
//! Bluetooth sockets, with no daemon: an L2CAP socket on the attribute
//! protocol's fixed channel, over which [`crate::linux::att`] speaks.
//!
//! The adapter is named as the kernel names it, `hci0`, and its own device
//! address is asked of it, to bind the socket to that adapter and no
//! other. The sensor is named by its device address and the type of it,
//! public or random, which an LE connection needs and which cannot be told
//! from the address.
//!
//! Nothing here pairs: a connection is made as the kernel makes one with
//! no security asked for.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

/// The kernel's address family for Bluetooth.
const AF_BLUETOOTH: libc::c_int = 31;

/// The L2CAP protocol, within the family.
const BTPROTO_L2CAP: libc::c_int = 0;

/// The HCI protocol, within the family: the socket an adapter is asked
/// about through.
const BTPROTO_HCI: libc::c_int = 1;

/// `HCIGETDEVINFO`, `_IOR('H', 211, int)`: an adapter's information.
const HCIGETDEVINFO: libc::c_ulong = 0x8004_48d3;

/// The fixed L2CAP channel the attribute protocol runs on (Core
/// Specification Vol 3 Part A 2.1).
const ATT_CID: u16 = 0x0004;

/// The address type of an LE public address, as the kernel numbers it.
const BDADDR_LE_PUBLIC: u8 = 1;

/// The address type of an LE random address, as the kernel numbers it.
const BDADDR_LE_RANDOM: u8 = 2;

/// The bit of an adapter's flags that says it is up.
const HCI_UP: u32 = 1 << 0;

/// The size of the kernel's `struct hci_dev_info`.
const DEV_INFO_SIZE: usize = 92;

/// Where its device address starts in it.
const DEV_INFO_BDADDR: usize = 10;

/// Where its flags start in it.
const DEV_INFO_FLAGS: usize = 16;

/// Room for the kernel's `struct hci_dev_info`, aligned as its 32-bit
/// members need.
#[repr(C, align(4))]
struct DevInfo([u8; 128]);

// The room is enough for what the kernel writes.
const _: () = assert!(DEV_INFO_SIZE <= std::mem::size_of::<DevInfo>());

/// The kernel's `struct sockaddr_l2`: an L2CAP socket's address.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct SockaddrL2 {
    /// Always [`AF_BLUETOOTH`].
    family: libc::sa_family_t,
    /// The protocol and service multiplexer, little-endian: nought for a
    /// fixed channel.
    psm: u16,
    /// The device address, least significant byte first.
    bdaddr: [u8; 6],
    /// The channel, little-endian.
    cid: u16,
    /// The address's type: one of the `BDADDR_` numbers.
    bdaddr_type: u8,
}

/// Which kind of device address the sensor has: an LE connection must say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressType {
    /// One the maker registered with the IEEE: fixed for the sensor.
    Public,
    /// One the sensor made for itself: static, or one that changes.
    Random,
}

/// A device address as it is written, `AA:BB:CC:DD:EE:FF`, most
/// significant byte first.
pub type Address = [u8; 6];

/// What kind of failure an adapter's or a connection's was, for a message
/// to say what to do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// There is no adapter of that name.
    NoAdapter,
    /// The kernel has no Bluetooth.
    NoBluetooth,
    /// Another socket holds the sensor's attribute channel.
    Busy,
    /// The sensor did not answer the connection.
    NoAnswer,
    /// The user may not use the adapter.
    NotPermitted,
    /// Anything else.
    Other,
}

impl Failure {
    /// Says what kind of failure an error is.
    ///
    /// # Arguments
    ///
    /// * `e` - The error.
    ///
    /// # Returns
    ///
    /// Its kind.
    pub fn of(e: &std::io::Error) -> Failure {
        match e.raw_os_error() {
            Some(libc::ENODEV) => Failure::NoAdapter,
            Some(libc::EAFNOSUPPORT | libc::EPROTONOSUPPORT) => {
                Failure::NoBluetooth
            }
            Some(libc::EBUSY | libc::EALREADY | libc::EISCONN) => Failure::Busy,
            Some(libc::EHOSTDOWN | libc::ETIMEDOUT | libc::EHOSTUNREACH) => {
                Failure::NoAnswer
            }
            Some(libc::EACCES | libc::EPERM) => Failure::NotPermitted,
            _ => Failure::Other,
        }
    }
}

/// Writes a device address as it is written.
///
/// # Arguments
///
/// * `address` - The address, most significant byte first.
///
/// # Returns
///
/// It, as six pairs of upper-case hexadecimal digits with colons between.
pub fn written(address: &Address) -> String {
    address
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Makes a Bluetooth socket.
///
/// # Arguments
///
/// * `kind`     - The socket type.
/// * `protocol` - The protocol.
///
/// # Returns
///
/// The socket.
///
/// # Errors
///
/// What the system said: `EAFNOSUPPORT` where the kernel has no Bluetooth.
fn socket(
    kind: libc::c_int,
    protocol: libc::c_int,
) -> std::io::Result<OwnedFd> {
    // SAFETY: socket takes numbers and returns a new descriptor or -1.
    let fd = unsafe {
        libc::socket(AF_BLUETOOTH, kind | libc::SOCK_CLOEXEC, protocol)
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: fd is a new descriptor, owned by nothing else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Reads an adapter's name as the kernel numbers it: `hci` and its number.
///
/// # Arguments
///
/// * `adapter` - The name.
///
/// # Returns
///
/// Its number, or `None` for a name not of that form.
pub fn adapter_number(adapter: &str) -> Option<u16> {
    let digits = adapter.strip_prefix("hci")?;
    if digits.is_empty()
        || !digits.bytes().all(|b| b.is_ascii_digit())
        || (digits.len() > 1 && digits.starts_with('0'))
    {
        return None;
    }
    digits.parse().ok()
}

/// What an adapter is asked for: whether it is up, and its own address.
///
/// # Arguments
///
/// * `adapter` - Its name, `hci0`.
///
/// # Returns
///
/// Whether it is up, and its device address, most significant byte first.
///
/// # Errors
///
/// `ENODEV` where there is no such adapter, `EAFNOSUPPORT` where the
/// kernel has no Bluetooth, `InvalidInput` for a name not of the form, and
/// what else the system said.
pub fn adapter(adapter: &str) -> std::io::Result<(bool, Address)> {
    let number = adapter_number(adapter).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{adapter:?} is not an adapter's name, such as hci0"),
        )
    })?;
    let hci = socket(libc::SOCK_RAW, BTPROTO_HCI)?;
    let mut info = DevInfo([0; 128]);
    let bytes = &mut info.0;
    bytes[..2].copy_from_slice(&number.to_ne_bytes());
    // SAFETY: HCIGETDEVINFO reads the adapter's number from the start of
    // the structure and writes the structure, DEV_INFO_SIZE bytes, which
    // the buffer has room for, aligned as the structure is.
    let done = unsafe {
        libc::ioctl(hci.as_raw_fd(), HCIGETDEVINFO as _, bytes.as_mut_ptr())
    };
    if done < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let flags = u32::from_ne_bytes(
        bytes[DEV_INFO_FLAGS..DEV_INFO_FLAGS + 4]
            .try_into()
            .expect("four bytes"),
    );
    let mut address = [0u8; 6];
    for (to, from) in address
        .iter_mut()
        .zip(bytes[DEV_INFO_BDADDR..DEV_INFO_BDADDR + 6].iter().rev())
    {
        *to = *from;
    }
    Ok((flags & HCI_UP != 0, address))
}

/// An L2CAP address on ATT's channel.
///
/// # Arguments
///
/// * `address` - The device address, most significant byte first.
/// * `kind`    - Its type.
///
/// # Returns
///
/// The socket address.
fn on_att(address: &Address, kind: AddressType) -> SockaddrL2 {
    let mut bdaddr = *address;
    bdaddr.reverse();
    SockaddrL2 {
        family: AF_BLUETOOTH as libc::sa_family_t,
        psm: 0,
        bdaddr,
        cid: ATT_CID.to_le(),
        bdaddr_type: match kind {
            AddressType::Public => BDADDR_LE_PUBLIC,
            AddressType::Random => BDADDR_LE_RANDOM,
        },
    }
}

/// Connects to a sensor's attribute protocol over LE, through one adapter.
///
/// Waits as the kernel waits for the connection: until it is made, or the
/// kernel's own timeout for one ends it.
///
/// # Arguments
///
/// * `local`  - The adapter's own address, as [`adapter`] gives it.
/// * `remote` - The sensor's device address.
/// * `kind`   - The type of the sensor's address.
///
/// # Returns
///
/// The connection, a socket that keeps each packet whole.
///
/// # Errors
///
/// What the system said: commonly `EHOSTDOWN` or `ETIMEDOUT` where the
/// sensor is not advertising within range, and `EAFNOSUPPORT` where the
/// kernel has no Bluetooth.
pub fn connect(
    local: &Address,
    remote: &Address,
    kind: AddressType,
) -> std::io::Result<OwnedFd> {
    let fd = socket(libc::SOCK_SEQPACKET, BTPROTO_L2CAP)?;
    let length = std::mem::size_of::<SockaddrL2>() as libc::socklen_t;
    // The adapter's own address, which is public as an adapter's is.
    let here = on_att(local, AddressType::Public);
    // SAFETY: bind reads `length` bytes of the address, which is that
    // long.
    if unsafe {
        libc::bind(fd.as_raw_fd(), (&here as *const SockaddrL2).cast(), length)
    } < 0
    {
        return Err(std::io::Error::last_os_error());
    }
    let there = on_att(remote, kind);
    loop {
        // SAFETY: connect reads `length` bytes of the address, which is
        // that long.
        if unsafe {
            libc::connect(
                fd.as_raw_fd(),
                (&there as *const SockaddrL2).cast(),
                length,
            )
        } == 0
        {
            return Ok(fd);
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernels_structures_are_the_size_it_takes() {
        // sockaddr_l2: 2 + 2 + 6 + 2 + 1, padded to its alignment.
        assert_eq!(std::mem::size_of::<SockaddrL2>(), 14);
        // _IOR('H', 211, int): read, 4 bytes, type 'H', number 211.
        assert_eq!(
            HCIGETDEVINFO,
            (2 << 30) | (4 << 16) | ((b'H' as libc::c_ulong) << 8) | 211
        );
    }

    #[test]
    fn an_adapters_name_is_read_strictly() {
        assert_eq!(adapter_number("hci0"), Some(0));
        assert_eq!(adapter_number("hci12"), Some(12));
        for bad in ["hci", "hci01", "hci 0", "hci0 ", "HCI0", "hciO", "hci-1"] {
            assert_eq!(adapter_number(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn an_address_is_sent_least_significant_byte_first() {
        let address = [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff];
        let sent = on_att(&address, AddressType::Random);
        assert_eq!(sent.bdaddr, [0xff, 0xee, 0xdd, 0xcc, 0xbb, 0xaa]);
        assert_eq!(sent.bdaddr_type, BDADDR_LE_RANDOM);
        assert_eq!(u16::from_le(sent.cid), 4);
        assert_eq!(written(&address), "AA:BB:CC:DD:EE:FF");
    }

    #[test]
    fn a_failure_is_told_by_its_error() {
        let of = |n| Failure::of(&std::io::Error::from_raw_os_error(n));
        assert_eq!(of(libc::ENODEV), Failure::NoAdapter);
        assert_eq!(of(libc::EBUSY), Failure::Busy);
        assert_eq!(of(libc::ETIMEDOUT), Failure::NoAnswer);
        assert_eq!(of(libc::EIO), Failure::Other);
    }

    #[test]
    fn an_adapter_that_is_not_there_is_said() {
        // hci999 is no machine's: refused by the kernel, or by a kernel
        // without Bluetooth.
        let e = adapter("hci999").expect_err("no such adapter");
        assert!(
            matches!(
                e.raw_os_error(),
                Some(libc::ENODEV | libc::EAFNOSUPPORT | libc::EPERM)
            ),
            "{e}"
        );
    }
}
