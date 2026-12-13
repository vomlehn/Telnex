//! The simulation of a usb device: a vendor-specific USB device.
//!
//! Nothing of its own to run yet. Where its node gives a `sim_address`,
//! tcspecial reaches it over UDP there, and the simulator is a UDP device at
//! that address, sending each reading as tcspecial reads one from the
//! device's IN endpoint and taking what tcspecial sends its OUT endpoint --
//! see [`crate::node::device::network`]. Where it gives none, it is refused:
//! its dummy device is one played through the kernel's raw-gadget on
//! dummy_hcd, which lives only while the program playing it holds it, and
//! playing one here is not built yet. See "Usb Devices: a Vendor-Specific
//! Device" in `docs/tcspecial-design.rst`, and `tcsprotocol::simulable`,
//! which says so for tcs-verify too, and holds the test of it.
