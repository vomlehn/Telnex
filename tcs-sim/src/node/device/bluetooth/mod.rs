//! The simulation of a bluetooth device: one value of a Bluetooth Low
//! Energy sensor.
//!
//! Nothing of its own to run. Where its node gives a `sim_address`,
//! tcspecial reaches it over UDP there, and the simulator is a UDP device at
//! that address, sending each reading as tcspecial reads or is notified of
//! the value, and taking what tcspecial writes to it -- see
//! [`crate::node::device::network`]. Where it gives none, it is refused:
//! there is no dummy Bluetooth sensor yet. See "Bluetooth Devices: a
//! Sensor's Characteristic" in `docs/tcspecial-design.rst`, and
//! `tcsprotocol::simulable`, which says so for tcs-verify too, and holds the
//! test of it.
