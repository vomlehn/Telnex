//! A usb device: a vendor-specific USB device, read and written through its
//! own endpoints with no kernel driver between.
//!
//! Many instruments speak USB with a protocol of their own, and no class
//! driver in the kernel knows them: a spectrometer, a data logger, a
//! motor controller. A `usb` node reaches one through usbfs, the kernel's
//! raw access to a USB device, as libusb does: what is read from its IN
//! endpoint is a reading, and what reaches its `moc-in` is sent to its OUT
//! endpoint. See "Usb Devices: a Vendor-Specific Device" in
//! `docs/tcspecial-design.rst`.
//!
//! A device that has a class driver is reached through that driver's own
//! type: a USB serial adapter as `serial`, a USB joystick as `evdev`, a USB
//! camera as `v4l2`. An interface a kernel driver holds is refused, not
//! taken from it.
//!
//! The device is found by its vendor and product IDs, and its serial number
//! where two of a kind may be plugged in, because the bus and device
//! numbers usbfs names it by change as it is plugged in. "Endpoint" here is
//! USB's word, a numbered channel on the device, written `in_endpoint` and
//! `out_endpoint`; it is not tcspecial's endpoint, the way a node reaches
//! its device.
//!
//! Only bulk and interrupt endpoints, on an interface's first alternate
//! setting: control and isochronous transfers are not supported.

use serde::{Deserialize, Serialize};

use crate::endpoint_config::{
    reject_foreign_fields, reject_stream, EndpointConfigResult, GroupKind,
    LinkTerms,
};

/// The attributes that locate a usb device, in the order its section of
/// the design gives them.
pub const LOCATORS: [&str; 3] = ["vendor", "product", "serial"];

/// The attributes only a usb node has besides those that locate it: its
/// USB endpoints.
pub const ATTRIBUTES: [&str; 2] = ["in_endpoint", "out_endpoint"];

/// A usb device's link terms, of which it has none: what it is is its IDs,
/// and its USB endpoints are its own attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbParams;

/// What a usb device says about its link, which is nothing.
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
/// where a read ends, which a USB transfer has no need of: it ends where
/// the device ends it.
pub(crate) fn group_kind_of(
    name: &str,
    g: LinkTerms,
) -> EndpointConfigResult<GroupKind> {
    reject_foreign_fields(name, "usb", &g, &[])?;
    reject_stream(name, "usb", g.stream.is_some())?;
    Ok(GroupKind::Usb(UsbParams))
}

/// Reads a vendor or product ID.
///
/// # Arguments
///
/// * `what`      - The node's name, for the messages.
/// * `attribute` - `vendor` or `product`.
/// * `value`     - What the node gives.
///
/// # Returns
///
/// The ID.
///
/// # Errors
///
/// A message naming the node and the attribute for anything but a whole
/// number of at most 16 bits.
pub(crate) fn id_of(
    what: &str,
    attribute: &str,
    value: &str,
) -> Result<u16, String> {
    crate::whole::whole_u16(value).map_err(|_| {
        format!(
            "\"{what}\": {attribute} is \"{value}\", which is not a USB ID: \
             give the four hexadecimal digits `lsusb` shows for it, written \
             0x1234"
        )
    })
}

/// Reads a serial number.
///
/// # Arguments
///
/// * `what`  - The node's name, for the messages.
/// * `value` - What the node gives.
///
/// # Returns
///
/// It.
///
/// # Errors
///
/// A message naming the node for one that is empty, has spaces at either
/// end, or a character that is not printable.
pub(crate) fn serial_of(what: &str, value: &str) -> Result<String, String> {
    if value.is_empty()
        || value.trim() != value
        || value.chars().any(|c| c.is_control())
    {
        return Err(format!(
            "\"{what}\": serial is \"{value}\", which is not a serial \
             number: give it as `lsusb -v` shows it under iSerial, with no \
             spaces before or after"
        ));
    }
    Ok(value.to_string())
}

/// Reads a USB endpoint's address.
///
/// # Arguments
///
/// * `what`      - The node's name, for the messages.
/// * `attribute` - `in_endpoint` or `out_endpoint`.
/// * `value`     - What the node gives.
///
/// # Returns
///
/// The address: `0x81` to `0x8f` IN, `0x01` to `0x0f` OUT.
///
/// # Errors
///
/// A message naming the node and the attribute for anything else,
/// endpoint 0, the control endpoint, among them.
pub(crate) fn endpoint_of(
    what: &str,
    attribute: &str,
    value: &str,
) -> Result<u8, String> {
    let into = attribute == "in_endpoint";
    let (least, most) = if into { (0x81, 0x8f) } else { (0x01, 0x0f) };
    match crate::whole::whole_u32(value) {
        Ok(address) if (least..=most).contains(&address) => Ok(address as u8),
        _ => Err(format!(
            "\"{what}\": {attribute} is \"{value}\", which is not the address \
             of an {} USB endpoint: give one from {least:#04x} to {most:#04x}, \
             as `lsusb -v` shows it under bEndpointAddress",
            if into { "IN" } else { "OUT" }
        )),
    }
}

/// The name of the kernel's dummy host controller, `dummy_hcd`, whose
/// devices are the dummy ones: a device under its platform device is one
/// a program plays through raw-gadget. From
/// `drivers/usb/gadget/udc/dummy_hcd.c`.
pub const DUMMY_DRIVER: &str = "dummy_hcd";

/// What a simulated run asks to change on a usb node that is a real
/// device.
const TO_SIMULATE: &str =
    "play the device through raw-gadget on dummy_hcd, the kernel's dummy \
     host controller, or give a sim_address for tcs-sim to send its \
     readings to";

/// Judges whether a USB device is a dummy device: one on dummy_hcd's host
/// controller. See [`crate::simulate`].
///
/// # Arguments
///
/// * `host` - The host, whose `/sys` is read.
/// * `usb`  - The device's IDs.
///
/// # Returns
///
/// The judgement, with what to change if it is a real device.
pub fn judged(
    host: &crate::simulate::Host,
    usb: &crate::types::UsbConfig,
) -> crate::simulate::Judged {
    use crate::simulate::Judged;
    let named = named(usb);
    #[cfg(target_os = "linux")]
    {
        use tcsos::linux::usbfs::{find, NotFound, Wanted};
        let wanted = Wanted {
            vendor: usb.vendor,
            product: usb.product,
            serial: usb.serial.clone(),
        };
        match find(&host.sys, &wanted) {
            Ok(found) => device_judged(host, &named, &found.sys),
            Err(NotFound::None) => Judged::cannot_tell(
                format!("no USB device {named} is plugged in"),
                "vendor",
                TO_SIMULATE,
            ),
            Err(NotFound::Several(_)) => Judged::cannot_tell(
                format!(
                    "more than one USB device {named} is plugged in: give \
                     its serial"
                ),
                "serial",
                TO_SIMULATE,
            ),
            Err(NotFound::Unreadable(why)) => {
                Judged::cannot_tell(why, "vendor", TO_SIMULATE)
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = host;
        Judged::cannot_tell(
            format!("USB device {named} is reached through Linux's usbfs"),
            "vendor",
            TO_SIMULATE,
        )
    }
}

/// A device's IDs as a message names them, `1209:0001`, and its serial
/// number.
///
/// # Arguments
///
/// * `usb` - The device.
///
/// # Returns
///
/// Its name.
pub fn named(usb: &crate::types::UsbConfig) -> String {
    match &usb.serial {
        Some(serial) => {
            format!("{:04x}:{:04x} serial {serial}", usb.vendor, usb.product)
        }
        None => format!("{:04x}:{:04x}", usb.vendor, usb.product),
    }
}

/// The usbfs directories of dummy_hcd's buses, `/dev/bus/usb/BBB`, where a
/// device played on it appears: what a player watches for udev's handing
/// its node over. See `tcsos::linux::raw_gadget::played`.
///
/// # Arguments
///
/// * `host` - The host, whose `/sys` is read.
///
/// # Returns
///
/// Each.
///
/// # Errors
///
/// Why there is none: no `dummy_hcd` host controller, or `/sys` cannot be
/// read.
pub fn dummy_buses(
    host: &crate::simulate::Host,
) -> Result<Vec<std::path::PathBuf>, String> {
    let platform = host.sys.join("bus/platform/devices");
    let mut buses = Vec::new();
    for entry in std::fs::read_dir(&platform)
        .map_err(|e| format!("cannot list {}: {e}", platform.display()))?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(&format!("{DUMMY_DRIVER}.")) {
            continue;
        }
        for hub in std::fs::read_dir(entry.path())
            .map_err(|e| format!("cannot list {name}: {e}"))?
            .flatten()
        {
            let number = std::fs::read_to_string(hub.path().join("busnum"));
            if let Ok(number) = number {
                let number: u32 = number.trim().parse().map_err(|_| {
                    format!("{name}'s busnum is not a number: {number}")
                })?;
                buses.push(std::path::PathBuf::from(format!(
                    "/dev/bus/usb/{number:03}"
                )));
            }
        }
    }
    if buses.is_empty() {
        return Err(format!("there is no {DUMMY_DRIVER} host controller"));
    }
    Ok(buses)
}

/// Holds a run to one USB device played on dummy_hcd: it has one device
/// controller, and a program plays one device on it, until it ends. A
/// second is refused, naming both, and told to give one a `sim_address`.
///
/// # Arguments
///
/// * `played` - The names of the USB devices tcs-sim is to play, those
///              with no `sim_address`.
///
/// # Errors
///
/// A message naming the first two.
pub fn one_played(played: &[&str]) -> Result<(), String> {
    match played {
        [first, second, ..] => Err(format!(
            "{first} and {second} are both USB devices with no sim_address, \
             and tcs-sim plays one at a time, dummy_hcd having one device \
             controller: give {second} a sim_address, such as \
             127.0.0.1:7950, for tcspecial to reach it over UDP"
        )),
        _ => Ok(()),
    }
}

/// Judges a USB device by the host controller it is on.
///
/// # Arguments
///
/// * `host`   - The host, whose `/sys` is read.
/// * `named`  - The device's name, for the messages.
/// * `device` - Its directory under `/sys`, links followed.
///
/// # Returns
///
/// A dummy device when it is under dummy_hcd's platform device, and
/// hardware otherwise.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn device_judged(
    host: &crate::simulate::Host,
    named: &str,
    device: &std::path::Path,
) -> crate::simulate::Judged {
    use crate::simulate::Judged;
    let platform = host.sys.join("devices/platform");
    let on_dummy = device.strip_prefix(&platform).is_ok_and(|rest| {
        rest.components().next().is_some_and(|first| {
            let first = first.as_os_str().to_string_lossy();
            first == DUMMY_DRIVER
                || first.starts_with(&format!("{DUMMY_DRIVER}."))
        })
    });
    if on_dummy {
        Judged::dummy(
            format!("USB device {named} is on {DUMMY_DRIVER}, the kernel's"),
            "vendor",
            TO_SIMULATE,
        )
    } else {
        Judged::hardware(
            format!("USB device {named} is a real one"),
            "vendor",
            TO_SIMULATE,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulate::{Host, Verdict};

    /// IDs are 16 bits, written as `lsusb` shows them or in decimal.
    #[test]
    fn an_id_is_sixteen_bits() {
        assert_eq!(id_of("d", "vendor", "0x1209"), Ok(0x1209));
        assert_eq!(id_of("d", "vendor", "4617"), Ok(0x1209));
        for bad in ["0x10000", "1209z", "", "-1"] {
            assert!(id_of("d", "vendor", bad).is_err(), "{bad:?}");
        }
    }

    /// An endpoint's address is held to its direction, and endpoint 0 is
    /// refused both ways.
    #[test]
    fn an_endpoint_is_held_to_its_direction() {
        assert_eq!(endpoint_of("d", "in_endpoint", "0x81"), Ok(0x81));
        assert_eq!(endpoint_of("d", "out_endpoint", "0x0f"), Ok(0x0f));
        for (attribute, bad) in [
            ("in_endpoint", "0x01"),
            ("in_endpoint", "0x80"),
            ("in_endpoint", "0x90"),
            ("out_endpoint", "0x81"),
            ("out_endpoint", "0"),
            ("out_endpoint", "0x10"),
        ] {
            let why = endpoint_of("d", attribute, bad).expect_err(bad);
            assert!(why.contains(attribute), "{why}");
        }
    }

    /// A serial number is taken as it is written, and refused with spaces
    /// at either end, empty, or with a control character.
    #[test]
    fn a_serial_is_held_to_its_form() {
        assert_eq!(serial_of("d", "A1 B2"), Ok("A1 B2".to_string()));
        for bad in ["", " A1", "A1 ", "A\t1"] {
            assert!(serial_of("d", bad).is_err(), "{bad:?}");
        }
    }

    /// dummy_hcd's buses are found by its platform devices' root hubs, and
    /// any other controller's are not; with none, it says so.
    #[test]
    fn dummy_hcds_buses_are_found() {
        let dir = tempfile::tempdir().expect("a directory");
        let platform = dir.path().join("bus/platform/devices");
        for (controller, hub, bus) in [
            ("dummy_hcd.0", "usb3", "3"),
            ("dummy_hcd.1", "usb4", "4"),
            ("xhci-hcd.0", "usb1", "1"),
        ] {
            let at = platform.join(controller).join(hub);
            std::fs::create_dir_all(&at).expect("made");
            std::fs::write(at.join("busnum"), format!("{bus}\n"))
                .expect("written");
        }
        let host = Host {
            sys: dir.path().to_path_buf(),
        };
        let mut buses = dummy_buses(&host).expect("found");
        buses.sort();
        assert_eq!(
            buses,
            [
                std::path::PathBuf::from("/dev/bus/usb/003"),
                std::path::PathBuf::from("/dev/bus/usb/004")
            ]
        );
        std::fs::remove_dir_all(platform.join("dummy_hcd.0")).expect("gone");
        std::fs::remove_dir_all(platform.join("dummy_hcd.1")).expect("gone");
        let why = dummy_buses(&host).expect_err("none");
        assert!(why.contains("no dummy_hcd host controller"), "{why}");
    }

    /// One USB device is played in a run; a second is refused, naming
    /// both, and told to give it a sim_address.
    #[test]
    fn one_usb_device_is_played_in_a_run() {
        assert_eq!(one_played(&[]), Ok(()));
        assert_eq!(one_played(&["spectrometer"]), Ok(()));
        let why =
            one_played(&["spectrometer", "camera", "third"]).expect_err("two");
        assert!(
            why.starts_with("spectrometer and camera are both USB devices")
                && why.contains("give camera a sim_address"),
            "{why}"
        );
    }

    /// Only a device under dummy_hcd's platform device is a dummy; one on
    /// a PCI host controller is a real one.
    #[test]
    fn only_a_device_on_dummy_hcd_is_a_dummy() {
        let host = Host {
            sys: std::path::PathBuf::from("/sys"),
        };
        let judge = |device: &str| {
            device_judged(&host, "1209:0001", std::path::Path::new(device))
                .verdict
        };
        assert_eq!(
            judge("/sys/devices/platform/dummy_hcd.0/usb3/3-1"),
            Verdict::Dummy
        );
        assert_eq!(
            judge("/sys/devices/pci0000:00/0000:00:14.0/usb1/1-1"),
            Verdict::Hardware
        );
        assert_eq!(
            judge("/sys/devices/platform/dummy_hcdx/usb3/3-1"),
            Verdict::Hardware
        );
    }
}
