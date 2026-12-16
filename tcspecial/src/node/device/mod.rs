//! What the vehicle carries, and the ground link with it.
//!
//! A device on a bus, a line the vehicle drives, a link to something aboard.
//! These are the types the configuration's `devices` section holds -- the
//! part that changes between missions, which is why the tree is divided this
//! way.
//!
//! Two of these are devices that are not hardware: `app_dev` and `app_all_dev`
//! are programs the mission wrote, run by tcspecial and read the way a sensor
//! is read. What a file may say about either is `tcsprotocol::node::app`,
//! that rule being one rule for all five app node types, and the interfaces
//! their programs are run with are `tcsapp`.
//!
//! `network` is here and serves two sections: a network device and the ground
//! link are the same endpoint code, a socket being a socket whichever end of
//! the mission is at the other end of it. That is why there is no `gateway`
//! directory -- see `tcsprotocol::node`.
//!
//! Which of the types are here is chosen when tcspecial is built: each is a
//! Cargo feature named as a configuration writes the type, and [`BUILT`] is
//! the list of those this build contains. `network` is always here, because
//! the ground link is one; its raw protocol is the feature `raw`. See "Which
//! Node Types Are Built" in docs/tcspecial-design.rst.
//!
//! [`BUILT`]: crate::node::device::BUILT

#[cfg(feature = "bluetooth")]
pub mod bluetooth;
#[cfg(feature = "can")]
pub mod can;
#[cfg(feature = "device-file")]
pub mod device_file;
#[cfg(feature = "evdev")]
pub mod evdev;
#[cfg(any(feature = "gpio_in", feature = "gpio_out", feature = "gpio_inout"))]
pub mod gpio;
#[cfg(feature = "hdlc")]
pub mod hdlc;
#[cfg(feature = "i2c")]
#[cfg_attr(not(target_os = "linux"), path = "i2c/elsewhere.rs")]
pub mod i2c;
#[cfg(feature = "i2c_tmass")]
pub mod i2c_tmass;
#[cfg(feature = "iio")]
pub mod iio;
pub mod network;
#[cfg(feature = "phc")]
pub mod phc;
#[cfg(feature = "rpmsg")]
pub mod rpmsg;
#[cfg(feature = "serial")]
pub mod serial;
#[cfg(feature = "spi")]
#[cfg_attr(not(target_os = "linux"), path = "spi/elsewhere.rs")]
pub mod spi;
#[cfg(feature = "spi_tmass")]
pub mod spi_tmass;
#[cfg(feature = "usb")]
pub mod usb;
#[cfg(feature = "v4l2")]
pub mod v4l2;
// A device that is a program rather than hardware: one that is asked for a
// reading, and one that is never asked.
pub mod app_all_dev;
pub mod app_dev;

/// The optional device types this build contains, as a configuration writes
/// them.
///
/// The one list of them: the check made as a configuration is loaded, the
/// startup summary and `tcspecial --types` all read it, so none can disagree
/// with the others about what was built. The words are
/// [`tcsprotocol::graph::built::OPTIONAL_TYPES`], in that order.
pub const BUILT: &[&str] = &[
    #[cfg(feature = "device-file")]
    "device-file",
    #[cfg(feature = "serial")]
    "serial",
    #[cfg(feature = "i2c")]
    "i2c",
    #[cfg(feature = "spi")]
    "spi",
    #[cfg(feature = "i2c_tmass")]
    "i2c_tmass",
    #[cfg(feature = "spi_tmass")]
    "spi_tmass",
    #[cfg(feature = "can")]
    "can",
    #[cfg(feature = "iio")]
    "iio",
    #[cfg(feature = "evdev")]
    "evdev",
    #[cfg(feature = "phc")]
    "phc",
    #[cfg(feature = "v4l2")]
    "v4l2",
    #[cfg(feature = "usb")]
    "usb",
    #[cfg(feature = "bluetooth")]
    "bluetooth",
    #[cfg(feature = "rpmsg")]
    "rpmsg",
    #[cfg(feature = "gpio_in")]
    "gpio_in",
    #[cfg(feature = "gpio_out")]
    "gpio_out",
    #[cfg(feature = "gpio_inout")]
    "gpio_inout",
    #[cfg(feature = "hdlc")]
    "hdlc",
    #[cfg(feature = "raw")]
    "raw",
];

// A type the platform cannot have stops the build, rather than building a
// tcspecial that fails only when a node of the type is opened. Each of these
// is a Linux interface: a feature says what was chosen, and this says what is
// possible. GPIO lines, I2C devices and SPI peripherals are left out of
// this: where Linux's interfaces are not, they are built simulated only --
// reached at their sim_address, as the browser's examples reach them -- and
// a node that would open the real thing says so as it is opened.
#[cfg(all(feature = "can", not(target_os = "linux")))]
compile_error!(
    "the can device type needs Linux's SocketCAN, which this platform does \
     not have: build without the can feature"
);
#[cfg(all(feature = "iio", not(target_os = "linux")))]
compile_error!(
    "the iio device type needs Linux's Industrial I/O subsystem, which this \
     platform does not have: build without the iio feature"
);
#[cfg(all(feature = "evdev", not(target_os = "linux")))]
compile_error!(
    "the evdev device type needs Linux's event devices, which this platform \
     does not have: build without the evdev feature"
);
#[cfg(all(feature = "phc", not(target_os = "linux")))]
compile_error!(
    "the phc device type needs Linux's PTP hardware clocks, which this \
     platform does not have: build without the phc feature"
);
#[cfg(all(feature = "bluetooth", not(target_os = "linux")))]
compile_error!(
    "the bluetooth device type needs Linux's Bluetooth sockets, which this \
     platform does not have: build without the bluetooth feature"
);
#[cfg(all(feature = "usb", not(target_os = "linux")))]
compile_error!(
    "the usb device type needs Linux's usbfs, which this platform does not \
     have: build without the usb feature"
);
#[cfg(all(feature = "v4l2", not(target_os = "linux")))]
compile_error!(
    "the v4l2 device type needs Linux's Video4Linux2, which this platform \
     does not have: build without the v4l2 feature"
);
#[cfg(all(feature = "rpmsg", not(target_os = "linux")))]
compile_error!(
    "the rpmsg device type needs Linux's rpmsg character devices, which this \
     platform does not have: build without the rpmsg feature"
);
#[cfg(all(feature = "hdlc", not(target_os = "linux")))]
compile_error!(
    "the hdlc device type needs Linux's generic HDLC, which this platform \
     does not have: build without the hdlc feature"
);

#[cfg(test)]
mod tests {
    use super::BUILT;
    use tcsprotocol::graph::built::OPTIONAL_TYPES;

    /// Built with its defaults, tcspecial contains every type a build may
    /// leave out, in the order that list has. A feature misnamed here, or a
    /// type added there and not here, is a type no build could contain.
    #[test]
    #[cfg(all(
        feature = "device-file",
        feature = "serial",
        feature = "i2c",
        feature = "spi",
        feature = "i2c_tmass",
        feature = "spi_tmass",
        feature = "can",
        feature = "iio",
        feature = "evdev",
        feature = "phc",
        feature = "v4l2",
        feature = "usb",
        feature = "bluetooth",
        feature = "rpmsg",
        feature = "gpio_in",
        feature = "gpio_out",
        feature = "gpio_inout",
        feature = "hdlc",
        feature = "raw"
    ))]
    fn every_type_is_built_by_default() {
        assert_eq!(BUILT, OPTIONAL_TYPES.as_slice());
    }

    /// Every word in the list is one a configuration can need: a word that
    /// was not would say a type was built that nothing could ask for.
    #[test]
    fn every_built_type_is_an_optional_type() {
        for built in BUILT {
            assert!(OPTIONAL_TYPES.contains(built), "{built}");
        }
    }

    /// The features in Cargo.toml are the optional types, exactly: one
    /// missing there could not be built, and one extra would build nothing.
    #[test]
    fn the_features_are_the_optional_types() {
        let manifest = include_str!("../../../Cargo.toml");
        let features = manifest
            .split("\n[features]\n")
            .nth(1)
            .expect("Cargo.toml has a [features] table");
        let features = features.split("\n[").next().unwrap_or(features);
        // Each type's feature is a line of its own, empty or naming the
        // types it brings with it -- a sensor on a thermal mass brings its
        // bus. Not the defaults, which span lines, not a feature that
        // brings in a dependency, which is no type, and not test code.
        let mut declared: Vec<&str> = features
            .lines()
            .filter_map(|line| {
                let (name, value) = line.split_once(" = ")?;
                (value.starts_with('[')
                    && value.ends_with(']')
                    && !value.contains("dep:")
                    && !crate::flight_checks::NEVER_FLIES.contains(&name))
                .then_some(name)
            })
            .collect();
        declared.sort_unstable();
        let mut optional = OPTIONAL_TYPES.to_vec();
        optional.sort_unstable();
        assert_eq!(declared, optional);
    }
}
