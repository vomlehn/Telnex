//! What the vehicle carries: the attributes, and how they are checked.
//!
//! Hardware on a bus, a line it drives, a link to something aboard. These are
//! the types the configuration's `devices` section holds, and the ones that
//! change between missions -- which is the reason the tree is divided this
//! way: what the vehicle carries this flight is read, reviewed and replaced as
//! a set.
//!
//! Two of this family's types are not here but in `super::app`: `app_dev` and
//! `app_all_dev`, which are devices that are programs rather than hardware on
//! a bus. What a file may say about one is what it may say about any app node,
//! and that rule is written once for both families.
//!
//! What opens one is `tcspecial::node::device`, and what simulates one when
//! there is no hardware is `tcs_sim::node::device`. How a simulated or dummy
//! device of each type is told from hardware is here, as each module's
//! `judged`: see `crate::simulate`. That is the one thing `network` holds, what
//! a network node may say being `crate::graph::reach`'s; a `network` or
//! `device-file` node is a real device, which the mode does not count.

pub mod bluetooth;
pub mod can;
pub mod evdev;
pub mod gpio;
pub mod hdlc;
pub mod i2c;
pub mod i2c_tmass;
pub mod iio;
pub mod network;
pub mod phc;
pub mod rpmsg;
pub mod serial;
pub mod spi;
pub mod spi_tmass;
pub mod usb;
pub mod v4l2;
