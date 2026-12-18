//! A USB device played from user space through the kernel's raw-gadget
//! interface, `/dev/raw-gadget`, on dummy_hcd's device controller: the
//! dummy device a usb node is flown against.
//!
//! dummy_hcd joins a device controller to a host controller in the one
//! kernel, so that a device played here is plugged into this machine: the
//! host side enumerates it and gives it a usbfs node, as it would a real
//! one. raw-gadget hands the device's side to a program: its control
//! requests, which this answers from the device's descriptors, and its
//! endpoints, which the program reads and writes.
//!
//! Only for tests and tcs-sim, which play the device: nothing flies with
//! it. Its calls block, as raw-gadget's do, so the control requests are
//! answered on a thread of their own, which lives as long as the process:
//! raw-gadget has no way to wake a thread waiting for its next request, and
//! the controller is let go only once nothing holds the device. So a
//! process plays one device, once. Linux alone.

use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::{Arc, Condvar, Mutex};

use crate::linux::ioctl::{ioc, IOC_READ, IOC_WRITE};

/// `UDC_NAME_LENGTH_MAX`.
const UDC_NAME_LENGTH_MAX: usize = 128;
/// `USB_SPEED_HIGH`.
const SPEED_HIGH: u8 = 3;
/// `USB_RAW_EVENT_CONTROL`.
const EVENT_CONTROL: u32 = 2;
/// The most a control request's data is, here: every descriptor this
/// gives fits.
const CONTROL_BYTES: usize = 256;

/// `struct usb_raw_init`.
#[repr(C)]
struct RawInit {
    /// The device controller's driver.
    driver_name: [u8; UDC_NAME_LENGTH_MAX],
    /// The device controller.
    device_name: [u8; UDC_NAME_LENGTH_MAX],
    /// The speed it is played at.
    speed: u8,
}

/// `struct usb_raw_event`, with room for a control request's eight bytes.
#[repr(C)]
#[derive(Debug, Default)]
struct RawEvent {
    /// Which event.
    type_: u32,
    /// How many bytes `data` holds: the room given, then the bytes come.
    length: u32,
    /// What came with it: a control request.
    data: [u8; 8],
}

/// `struct usb_raw_ep_io`, with room for a control request's data or one
/// endpoint transfer.
#[repr(C)]
struct RawIo<const N: usize> {
    /// The endpoint's handle; ignored on endpoint 0.
    ep: u16,
    /// Flags.
    flags: u16,
    /// How many bytes `data` holds.
    length: u32,
    /// The bytes.
    data: [u8; N],
}

/// `struct usb_endpoint_descriptor`, packed, as the kernel's is.
#[repr(C, packed)]
#[derive(Debug, Clone, Copy)]
struct RawEndpointDescriptor {
    /// Its length, seven.
    length: u8,
    /// `USB_DT_ENDPOINT`, five.
    descriptor_type: u8,
    /// Its address.
    address: u8,
    /// Its kind of transfer.
    attributes: u8,
    /// The most one packet carries.
    max_packet: u16,
    /// Its polling interval.
    interval: u8,
    /// Audio only.
    refresh: u8,
    /// Audio only.
    synch_address: u8,
}

const _: () = {
    assert!(std::mem::size_of::<RawInit>() == 257);
    assert!(std::mem::size_of::<RawEvent>() == 16);
    assert!(std::mem::size_of::<RawEndpointDescriptor>() == 9);
};

/// `USB_RAW_IOCTL_INIT`.
const INIT: libc::c_ulong =
    ioc(IOC_WRITE, b'U', 0, std::mem::size_of::<RawInit>());
/// `USB_RAW_IOCTL_RUN`.
const RUN: libc::c_ulong = ioc(0, b'U', 1, 0);
/// `USB_RAW_IOCTL_EVENT_FETCH`.
const EVENT_FETCH: libc::c_ulong = ioc(IOC_READ, b'U', 2, 8);
/// `USB_RAW_IOCTL_EP0_WRITE`.
const EP0_WRITE: libc::c_ulong = ioc(IOC_WRITE, b'U', 3, 8);
/// `USB_RAW_IOCTL_EP0_READ`.
const EP0_READ: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, b'U', 4, 8);
/// `USB_RAW_IOCTL_EP_ENABLE`.
const EP_ENABLE: libc::c_ulong = ioc(
    IOC_WRITE,
    b'U',
    5,
    std::mem::size_of::<RawEndpointDescriptor>(),
);
/// `USB_RAW_IOCTL_EP_WRITE`.
const EP_WRITE: libc::c_ulong = ioc(IOC_WRITE, b'U', 7, 8);
/// `USB_RAW_IOCTL_EP_READ`.
const EP_READ: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, b'U', 8, 8);
/// `USB_RAW_IOCTL_CONFIGURE`.
const CONFIGURE: libc::c_ulong = ioc(0, b'U', 9, 0);
/// `USB_RAW_IOCTL_VBUS_DRAW`.
const VBUS_DRAW: libc::c_ulong = ioc(IOC_WRITE, b'U', 10, 4);
/// `USB_RAW_IOCTL_EP0_STALL`.
const EP0_STALL: libc::c_ulong = ioc(0, b'U', 12, 0);

/// An endpoint the device has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MadeEndpoint {
    /// Its address: the high bit set for IN.
    pub address: u8,
    /// Whether it takes interrupt transfers, rather than bulk.
    pub interrupt: bool,
    /// The most one packet carries.
    pub max_packet: u16,
}

/// The device to play: what its descriptors say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadeDevice {
    /// The vendor ID.
    pub vendor: u16,
    /// The product ID.
    pub product: u16,
    /// Its product string.
    pub name: String,
    /// Its serial number.
    pub serial: String,
    /// Its endpoints, all on one vendor-specific interface, 0.
    pub endpoints: Vec<MadeEndpoint>,
}

impl MadeDevice {
    /// Makes the device's descriptor.
    ///
    /// # Returns
    ///
    /// Its 18 bytes, as the host asks for them.
    fn device_descriptor(&self) -> Vec<u8> {
        let mut d = vec![18, 1, 0x00, 0x02, 0xff, 0, 0, 64];
        d.extend_from_slice(&self.vendor.to_le_bytes());
        d.extend_from_slice(&self.product.to_le_bytes());
        // bcdDevice, then the strings' indexes: maker, product, serial;
        // then one configuration.
        d.extend_from_slice(&[0x00, 0x01, 1, 2, 3, 1]);
        d
    }

    /// Makes the configuration's descriptors, whole.
    ///
    /// # Returns
    ///
    /// The configuration's own, its one interface's and each endpoint's, one
    /// after another, as the host asks for them.
    fn configuration(&self) -> Vec<u8> {
        let mut body =
            vec![9, 4, 0, 0, self.endpoints.len() as u8, 0xff, 0, 0, 0];
        for endpoint in &self.endpoints {
            body.extend_from_slice(&[
                7,
                5,
                endpoint.address,
                if endpoint.interrupt { 3 } else { 2 },
            ]);
            body.extend_from_slice(&endpoint.max_packet.to_le_bytes());
            body.push(if endpoint.interrupt { 4 } else { 0 });
        }
        let total = (9 + body.len()) as u16;
        let mut d = vec![9, 2];
        d.extend_from_slice(&total.to_le_bytes());
        d.extend_from_slice(&[1, 1, 0, 0x80, 50]);
        d.extend_from_slice(&body);
        d
    }

    /// A string descriptor.
    ///
    /// # Arguments
    ///
    /// * `index` - Which: 0 for the languages, 1 the maker, 2 the product,
    ///             3 the serial number.
    ///
    /// # Returns
    ///
    /// It, or `None` for an index it has not.
    fn string(&self, index: u8) -> Option<Vec<u8>> {
        let text = match index {
            0 => return Some(vec![4, 3, 0x09, 0x04]),
            1 => "tcspecial tests",
            2 => self.name.as_str(),
            3 => self.serial.as_str(),
            _ => return None,
        };
        let mut d = vec![0, 3];
        for unit in text.encode_utf16() {
            d.extend_from_slice(&unit.to_le_bytes());
        }
        d[0] = d.len() as u8;
        Some(d)
    }
}

/// The handles raw-gadget gave the endpoints, once the host has chosen the
/// configuration.
#[derive(Debug, Default)]
struct Configured {
    /// Each endpoint's address and handle.
    handles: Vec<(u8, u16)>,
    /// Why playing the device failed, if it has.
    failed: Option<String>,
}

/// A device being played.
#[derive(Debug)]
pub struct Gadget {
    /// raw-gadget.
    file: Arc<File>,
    /// The endpoints' handles, set when the host configures the device.
    configured: Arc<(Mutex<Configured>, Condvar)>,
}

impl Gadget {
    /// Plugs a device in: opens raw-gadget, binds it to dummy_hcd's device
    /// controller, and answers the host's control requests on a thread of
    /// its own from then on.
    ///
    /// # Arguments
    ///
    /// * `device` - What the device is.
    ///
    /// # Returns
    ///
    /// The device, plugged in; [`Gadget::configured`] waits for the host to
    /// take it.
    ///
    /// # Errors
    ///
    /// What the system said: `ENOENT` where raw_gadget is not loaded,
    /// `EBUSY` where the controller is another's.
    pub fn plug_in(device: MadeDevice) -> std::io::Result<Gadget> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_CLOEXEC)
            .open("/dev/raw-gadget")?;
        let mut init = RawInit {
            driver_name: [0; UDC_NAME_LENGTH_MAX],
            device_name: [0; UDC_NAME_LENGTH_MAX],
            speed: SPEED_HIGH,
        };
        init.driver_name[..9].copy_from_slice(b"dummy_udc");
        init.device_name[..11].copy_from_slice(b"dummy_udc.0");
        ask(&file, INIT, &mut init)?;
        ask_none(&file, RUN)?;
        let file = Arc::new(file);
        let configured =
            Arc::new((Mutex::new(Configured::default()), Condvar::new()));
        let (thread_file, thread_configured) =
            (file.clone(), configured.clone());
        std::thread::Builder::new()
            .name("raw-gadget ep0".to_string())
            .spawn(move || {
                let failed = answer(&thread_file, &device, &thread_configured);
                let (lock, changed) = &*thread_configured;
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                state.failed = Some(match failed {
                    Err(e) => format!("answering the host failed: {e}"),
                    Ok(()) => "the host let go of the device".to_string(),
                });
                changed.notify_all();
            })?;
        Ok(Gadget { file, configured })
    }

    /// Waits for the host to configure the device.
    ///
    /// # Returns
    ///
    /// Once it has.
    ///
    /// # Errors
    ///
    /// Why playing the device failed first.
    pub fn configured(&self) -> Result<(), String> {
        let (lock, changed) = &*self.configured;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if !state.handles.is_empty() {
                return Ok(());
            }
            if let Some(why) = &state.failed {
                return Err(why.clone());
            }
            state = changed.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Finds the handle the kernel gave an endpoint as it was enabled.
    ///
    /// # Arguments
    ///
    /// * `address` - The endpoint.
    ///
    /// # Returns
    ///
    /// Its handle, which reading and writing it name it by.
    ///
    /// # Errors
    ///
    /// `ENOENT` where no endpoint has that address, or the host has not
    /// configured the device yet.
    fn handle(&self, address: u8) -> std::io::Result<u16> {
        let (lock, _) = &*self.configured;
        let state = lock.lock().unwrap_or_else(|e| e.into_inner());
        state
            .handles
            .iter()
            .find(|(a, _)| *a == address)
            .map(|(_, h)| *h)
            .ok_or_else(|| std::io::Error::from_raw_os_error(libc::ENOENT))
    }

    /// Sends bytes from an IN endpoint to the host, waiting until the host
    /// takes them.
    ///
    /// # Arguments
    ///
    /// * `address` - The endpoint.
    /// * `data`    - The bytes, at most 4096.
    ///
    /// # Errors
    ///
    /// What the system said.
    pub fn send(&self, address: u8, data: &[u8]) -> std::io::Result<()> {
        let mut io = RawIo::<4096> {
            ep: self.handle(address)?,
            flags: 0,
            length: data.len() as u32,
            data: [0; 4096],
        };
        io.data
            .get_mut(..data.len())
            .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EMSGSIZE))?
            .copy_from_slice(data);
        ask(&self.file, EP_WRITE, &mut io)
    }

    /// Takes what the host sends to an OUT endpoint, waiting until it does.
    ///
    /// # Arguments
    ///
    /// * `address` - The endpoint.
    /// * `into`    - Where the bytes go, at most 4096.
    ///
    /// # Returns
    ///
    /// How many came.
    ///
    /// # Errors
    ///
    /// What the system said.
    pub fn take(&self, address: u8, into: &mut [u8]) -> std::io::Result<usize> {
        let room = into.len().min(4096);
        let mut io = RawIo::<4096> {
            ep: self.handle(address)?,
            flags: 0,
            length: room as u32,
            data: [0; 4096],
        };
        let got = ask_count(&self.file, EP_READ, &mut io)?;
        into[..got].copy_from_slice(&io.data[..got]);
        Ok(got)
    }
}

/// Plays a device and waits until it can be used: the host has configured
/// it, and udev has given its usbfs node to the user who runs this, as the
/// rule tcs-helpers' `bin/mkusb` adds does a moment after the kernel makes
/// it root's. The bus directories are watched with inotify before the
/// device is plugged in, so that udev's change is not missed, and the node
/// is opened after each change: no pause, and no wait once it opens.
///
/// # Arguments
///
/// * `device`   - What the device is; its serial number tells it apart
///                from any other device of its IDs.
/// * `buses`    - The usbfs directories of dummy_hcd's buses,
///                `/dev/bus/usb/BBB`, where it will appear: see
///                `tcsprotocol::node::device::usb::dummy_buses`.
/// * `patience` - How long udev is given.
///
/// # Returns
///
/// The device, played until this process ends, and its usbfs node.
///
/// # Errors
///
/// What failed, in words: playing it, which needs raw_gadget loaded and
/// `/dev/raw-gadget` the user's; the host's configuring it; finding it; or
/// opening its node, which needs it the user's.
pub fn played(
    device: MadeDevice,
    buses: &[&std::path::Path],
    patience: std::time::Duration,
) -> Result<(Gadget, std::path::PathBuf), String> {
    use crate::linux::fs::{Changes, DirWatch};
    use crate::linux::usbfs::{find, Wanted};
    let wanted = Wanted {
        vendor: device.vendor,
        product: device.product,
        serial: Some(device.serial.clone()),
    };
    // Watched before the device is plugged in: see `DirWatch::until`.
    let watch = DirWatch::new(buses, Changes::Attributes)
        .map_err(|e| format!("cannot watch {buses:?}: {e}"))?;
    let gadget = Gadget::plug_in(device).map_err(|e| {
        format!("cannot play a USB device through /dev/raw-gadget: {e}")
    })?;
    gadget.configured()?;
    let found = find(std::path::Path::new("/sys"), &wanted)
        .map_err(|e| format!("the device played was not found: {e:?}"))?;
    let mut refused = None;
    let opened = watch
        .until(patience, || {
            match OpenOptions::new().read(true).write(true).open(&found.path) {
                Ok(_) => Some(()),
                Err(e) => {
                    refused = Some(e);
                    None
                }
            }
        })
        .map_err(|e| format!("cannot wait for udev: {e}"))?;
    if opened.is_none() {
        return Err(format!(
            "{} was plugged in, and is not this user's to open: {refused:?}",
            found.path.display()
        ));
    }
    Ok((gadget, found.path))
}

/// Answers the host's control requests for as long as the device is
/// played.
///
/// # Arguments
///
/// * `file`       - raw-gadget.
/// * `device`     - What the device is.
/// * `configured` - Where the endpoints' handles are put.
///
/// # Errors
///
/// What the system said.
fn answer(
    file: &File,
    device: &MadeDevice,
    configured: &(Mutex<Configured>, Condvar),
) -> std::io::Result<()> {
    loop {
        let mut event = RawEvent {
            length: 8,
            ..RawEvent::default()
        };
        ask(file, EVENT_FETCH, &mut event)?;
        if event.type_ != EVENT_CONTROL {
            continue;
        }
        let request = event.data;
        let (request_type, code) = (request[0], request[1]);
        let value = u16::from_le_bytes([request[2], request[3]]);
        let wanted = usize::from(u16::from_le_bytes([request[6], request[7]]));
        let to_host = request_type & 0x80 != 0;
        let reply: Option<Vec<u8>> = match (request_type, code) {
            // GET_DESCRIPTOR.
            (0x80, 6) => match (value >> 8) as u8 {
                1 => Some(device.device_descriptor()),
                2 => Some(device.configuration()),
                3 => device.string(value as u8),
                _ => None,
            },
            // GET_STATUS, of the device, an interface or an endpoint.
            (0x80..=0x82, 0) => Some(vec![0, 0]),
            // GET_CONFIGURATION.
            (0x80, 8) => Some(vec![1]),
            // SET_CONFIGURATION: the endpoints are enabled, and the
            // device configured, before it is acknowledged.
            (0x00, 9) => {
                let mut handles = Vec::new();
                for endpoint in &device.endpoints {
                    let mut descriptor = RawEndpointDescriptor {
                        length: 7,
                        descriptor_type: 5,
                        address: endpoint.address,
                        attributes: if endpoint.interrupt { 3 } else { 2 },
                        max_packet: endpoint.max_packet,
                        interval: if endpoint.interrupt { 4 } else { 0 },
                        refresh: 0,
                        synch_address: 0,
                    };
                    let handle = ask_count(file, EP_ENABLE, &mut descriptor)?;
                    handles.push((endpoint.address, handle as u16));
                }
                let mut draw: u32 = 50;
                ask(file, VBUS_DRAW, &mut draw)?;
                ask_none(file, CONFIGURE)?;
                let (lock, changed) = configured;
                lock.lock().unwrap_or_else(|e| e.into_inner()).handles =
                    handles;
                changed.notify_all();
                Some(Vec::new())
            }
            // SET_INTERFACE, to its one setting.
            (0x01, 11) if value == 0 => Some(Vec::new()),
            _ => None,
        };
        match reply {
            None => ask_none(file, EP0_STALL)?,
            Some(bytes) if to_host => {
                let length = bytes.len().min(wanted).min(CONTROL_BYTES);
                let mut io = RawIo::<CONTROL_BYTES> {
                    ep: 0,
                    flags: 0,
                    length: length as u32,
                    data: [0; CONTROL_BYTES],
                };
                io.data[..length].copy_from_slice(&bytes[..length]);
                ask(file, EP0_WRITE, &mut io)?;
            }
            // A request from the host with nothing to say back is
            // acknowledged by reading its (empty) data stage.
            Some(_) => {
                let mut io = RawIo::<0> {
                    ep: 0,
                    flags: 0,
                    length: 0,
                    data: [],
                };
                ask(file, EP0_READ, &mut io)?;
            }
        }
    }
}

/// Makes a request, retrying one a signal interrupted.
///
/// # Arguments
///
/// * `file`    - raw-gadget.
/// * `request` - The request number.
/// * `asked`   - What it carries.
///
/// # Errors
///
/// What the system said.
fn ask<T>(
    file: &File,
    request: libc::c_ulong,
    asked: &mut T,
) -> std::io::Result<()> {
    ask_count(file, request, asked).map(|_| ())
}

/// Makes a request, and gives what it answered: a count or a handle.
///
/// # Arguments
///
/// * `file`    - raw-gadget.
/// * `request` - The request number.
/// * `asked`   - What it carries.
///
/// # Returns
///
/// What the call returned.
///
/// # Errors
///
/// What the system said.
fn ask_count<T>(
    file: &File,
    request: libc::c_ulong,
    asked: &mut T,
) -> std::io::Result<usize> {
    loop {
        // SAFETY: each request is made with what its number says it
        // carries, which lives across the call; the descriptor is open.
        let said =
            unsafe { libc::ioctl(file.as_raw_fd(), request, asked as *mut T) };
        if said >= 0 {
            return Ok(said as usize);
        }
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EINTR) {
            return Err(e);
        }
    }
}

/// Makes a request that carries nothing.
///
/// # Arguments
///
/// * `file`    - raw-gadget.
/// * `request` - The request number.
///
/// # Errors
///
/// What the system said.
fn ask_none(file: &File, request: libc::c_ulong) -> std::io::Result<()> {
    loop {
        // SAFETY: a request that carries nothing; the descriptor is open.
        if unsafe { libc::ioctl(file.as_raw_fd(), request, 0) } >= 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EINTR) {
            return Err(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request numbers are the kernel's, as its header gives them.
    #[test]
    fn the_request_numbers_are_the_kernels() {
        assert_eq!(INIT, 0x4101_5500);
        assert_eq!(RUN, 0x0000_5501);
        assert_eq!(EVENT_FETCH, 0x8008_5502);
        assert_eq!(EP0_WRITE, 0x4008_5503);
        assert_eq!(EP0_READ, 0xc008_5504);
        assert_eq!(EP_ENABLE, 0x4009_5505);
        assert_eq!(EP_WRITE, 0x4008_5507);
        assert_eq!(EP_READ, 0xc008_5508);
        assert_eq!(CONFIGURE, 0x0000_5509);
        assert_eq!(VBUS_DRAW, 0x4004_550a);
        assert_eq!(EP0_STALL, 0x0000_550c);
    }

    /// The descriptors the device gives are the ones usbfs's reader finds
    /// its endpoints in: the two sides agree.
    #[test]
    fn the_descriptors_are_read_back_by_usbfs() {
        use crate::linux::usbfs::{endpoint_of, Kind};
        let device = MadeDevice {
            vendor: 0x1209,
            product: 0x0001,
            name: "sensor".to_string(),
            serial: "1".to_string(),
            endpoints: vec![
                MadeEndpoint {
                    address: 0x81,
                    interrupt: false,
                    max_packet: 512,
                },
                MadeEndpoint {
                    address: 0x02,
                    interrupt: true,
                    max_packet: 8,
                },
            ],
        };
        let all = [device.device_descriptor(), device.configuration()].concat();
        assert_eq!(all.len(), 18 + 9 + 9 + 7 + 7);
        let into = endpoint_of(&all, 1, 0x81).expect("IN");
        assert_eq!((into.kind, into.max_packet), (Kind::Bulk, 512));
        let out = endpoint_of(&all, 1, 0x02).expect("OUT");
        assert_eq!((out.kind, out.max_packet), (Kind::Interrupt, 8));
        assert_eq!(
            device.string(2),
            Some(vec![
                14, 3, b's', 0, b'e', 0, b'n', 0, b's', 0, b'o', 0, b'r', 0
            ])
        );
        assert_eq!(device.string(4), None);
    }
}
