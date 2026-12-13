//! The usb endpoint: a vendor-specific USB device, read and written
//! through its own USB endpoints with usbfs.
//!
//! Experimental: run against a device played through raw-gadget on
//! dummy_hcd, the kernel's dummy host controller, by
//! `tests/kernel-dummies.rs`, and against tcs-sim at a `sim_address` by
//! `tests/simulated-devices.rs`; see "What Is Supported and What Is
//! Experimental" in `docs/tcspecial-design.rst`.
//!
//! As it opens, the device is found by its IDs, its descriptors are read
//! for the interface each USB endpoint is on and the kind of transfer it
//! takes, and those interfaces are claimed: one a kernel driver holds is
//! refused, naming the driver, rather than taken from it. One transfer is
//! made for each direction then, with its own buffer, and reused, so that
//! moving bytes allocates nothing.
//!
//! The IN transfer is always outstanding, and a reading is what one
//! brings: the device says where it ends, with a short packet. What reaches
//! the node's moc-in is one OUT transfer; one sent while the last is still
//! outstanding is dropped and reported, as a write to a full socket is.
//!
//! Not locked against another tcspecial, as a serial line is (see
//! `crate::exclusive`): usbfs itself gives an interface to the first that
//! claims it, and refuses another with `EBUSY`.

use std::sync::Arc;

use log::info;
use tcsos::linux::usbfs::{
    find, Failure, NotFound, OpenError, Taken, Usb, Wanted,
};
use tcsos::wait::{Ready, Source};

use tcsprotocol::graph::largest::MOST_ANY;
use tcsprotocol::node::device::usb::named;
use tcsprotocol::{TcsError, TcsResult, UsbConfig};

use crate::endpoint::{
    wait_for_fds, EndpointReadable, EndpointWaitable, EndpointWritable,
    WaitResult,
};

/// A USB device, its interfaces claimed.
pub struct UsbEndpoint {
    /// The node this endpoint belongs to, for its messages.
    what: String,
    /// The device, shared with the writer: usbfs hands back whichever
    /// transfer finished, whoever asks.
    usb: Arc<Usb>,
    /// The device's IDs, for the messages.
    named: String,
}

impl UsbEndpoint {
    /// Finds the device the configuration names, claims the interfaces its
    /// USB endpoints are on, and starts reading its IN endpoint, if it has
    /// one; and logs what it is.
    ///
    /// # Arguments
    ///
    /// * `what`   - The node's name, for the endpoint's messages.
    /// * `config` - The device, its USB endpoints and how much one IN
    ///              transfer asks for.
    ///
    /// # Returns
    ///
    /// The endpoint, reading.
    ///
    /// # Errors
    ///
    /// `TcsError::Endpoint` if no one device matches, it cannot be opened,
    /// it has not the USB endpoints named or they are neither bulk nor
    /// interrupt, or a kernel driver holds an interface of theirs.
    pub fn new(what: &str, config: &UsbConfig) -> TcsResult<Self> {
        let named = named(config);
        let wanted = Wanted {
            vendor: config.vendor,
            product: config.product,
            serial: config.serial.clone(),
        };
        let found =
            find(std::path::Path::new("/sys"), &wanted).map_err(|e| {
                TcsError::Endpoint(match e {
                    NotFound::None => format!(
                        "{what}: no USB device {named} is plugged in: \
                         `lsusb` lists those that are, with their IDs"
                    ),
                    NotFound::Several(serials) => format!(
                        "{what}: {} USB devices {named} are plugged in, \
                         whose serial numbers are {}: give serial for the \
                         one meant",
                        serials.len(),
                        serials
                            .iter()
                            .map(|s| s.as_deref().unwrap_or("(none)"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    NotFound::Unreadable(why) => format!(
                        "{what}: cannot look for the USB device {named}: \
                         {why}"
                    ),
                })
            })?;
        let path = found.path.display().to_string();
        let usb = Usb::open(
            &found,
            config.in_endpoint,
            config.out_endpoint,
            config.in_transfer as usize,
            MOST_ANY,
        )
        .map_err(|e| {
            TcsError::Endpoint(match e {
                OpenError::Io(e) => format!(
                    "{what}: cannot open the USB device {named} ({path}): \
                     {e}. One that cannot be opened commonly needs a udev \
                     rule giving it to the user tcspecial runs as"
                ),
                other => format!(
                    "{what}: the USB device {named} ({path}): {other}: give \
                     in_endpoint and out_endpoint as `lsusb -v -d \
                     {:04x}:{:04x}` lists them under bEndpointAddress, on a \
                     vendor-specific interface",
                    config.vendor, config.product
                ),
            })
        })?;
        let address = |a: Option<u8>| match a {
            Some(a) => format!("{a:#04x}"),
            None => "none".to_string(),
        };
        info!(
            "{what}: the USB device {named} at {path}, IN endpoint {}, OUT \
             endpoint {}",
            address(config.in_endpoint),
            address(config.out_endpoint)
        );
        Ok(Self {
            what: what.to_string(),
            usb: Arc::new(usb),
            named,
        })
    }

    /// Makes the writer this endpoint is paired with, which sends through
    /// the device's OUT endpoint.
    ///
    /// # Returns
    ///
    /// The writer.
    pub fn writer(&self) -> UsbWriter {
        UsbWriter {
            what: self.what.clone(),
            usb: self.usb.clone(),
            named: self.named.clone(),
        }
    }
}

impl EndpointWaitable for UsbEndpoint {
    fn io_source(&self) -> Source {
        Source::from_raw_fd(self.usb.source())
    }

    /// Waits for a finished transfer, or a command.
    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointReadable for UsbEndpoint {
    /// What the IN transfer brought, if it has finished; nothing where it
    /// has not, or where what finished was the OUT one.
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize> {
        match self.usb.take(buffer) {
            Ok(Taken::Bytes(n)) => Ok(n),
            Ok(Taken::Nothing) => Ok(0),
            Err(e) => Err(TcsError::Endpoint(format!(
                "{}: the read from the USB device {} failed: {}",
                self.what,
                self.named,
                said(&e)
            ))),
        }
    }
}

/// The writer a USB device's endpoint is paired with.
pub struct UsbWriter {
    /// The node this endpoint belongs to, for its messages.
    what: String,
    /// The device, shared with the reader.
    usb: Arc<Usb>,
    /// The device's IDs, for the messages.
    named: String,
}

impl EndpointWaitable for UsbWriter {
    fn io_source(&self) -> Source {
        Source::from_raw_fd(self.usb.source())
    }

    /// Waits as the reader does.
    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointWritable for UsbWriter {
    /// Sends a datum as one OUT transfer; nothing, where the last is still
    /// outstanding, which the caller reports as dropped.
    fn write(&mut self, data: &[u8]) -> TcsResult<usize> {
        match self.usb.send(data) {
            Ok(()) => Ok(data.len()),
            Err(e) if Failure::of(&e) == Failure::Busy => Ok(0),
            Err(e) => Err(TcsError::Endpoint(format!(
                "{}: the write to the USB device {} failed: {}",
                self.what,
                self.named,
                said(&e)
            ))),
        }
    }
}

/// A transfer's failure, in words that say what commonly causes it.
///
/// # Arguments
///
/// * `e` - The failure.
///
/// # Returns
///
/// What to say.
fn said(e: &std::io::Error) -> String {
    match Failure::of(e) {
        Failure::Unplugged => "the device has been unplugged".to_string(),
        Failure::Stalled => {
            "the device stalled the USB endpoint, refusing what was asked \
             of it"
                .to_string()
        }
        Failure::TooLong => format!(
            "the device sent more than read_size allows ({e}): make \
             read_size a whole number of the endpoint's packets, as many as \
             one reading is"
        ),
        Failure::NoEndpoint => {
            "the node gives no USB endpoint for this direction".to_string()
        }
        Failure::Busy | Failure::Other => format!("{e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device that is not plugged in is reported by its IDs, and the
    /// message says how to list those that are.
    #[test]
    fn a_device_that_is_not_plugged_in_is_reported() {
        let config = UsbConfig {
            vendor: 0xffff,
            product: 0xfffe,
            serial: Some("none such".to_string()),
            in_endpoint: Some(0x81),
            out_endpoint: None,
            in_transfer: 64,
        };
        let said = match UsbEndpoint::new("spectrometer", &config) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("this host has a USB device ffff:fffe"),
        };
        assert!(
            said.contains("ffff:fffe serial none such")
                && said.contains("lsusb"),
            "{said}"
        );
    }
}
