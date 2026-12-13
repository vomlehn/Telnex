//! The simulation of a PTP hardware clock.
//!
//! Nothing of its own to run. Where its node gives a `sim_address`,
//! tcspecial reaches it over UDP there, and the simulator is a UDP device at
//! that address, sending each reading as tcspecial reads one from the clock
//! itself: the clock's time and its offset from the system's, eight bytes
//! each, signed, most significant first -- see
//! [`crate::node::device::network`]. Where it gives none, it is refused:
//! its dummy device is a netdevsim device's clock, which root makes and
//! whose time is the kernel's to keep, so tcs-sim could give it no reading
//! to report. See "Phc Devices: a PTP Hardware Clock" in
//! `docs/tcspecial-design.rst`, and `tcsprotocol::simulable`, which says so
//! for tcs-verify too, and holds the test of it. That the kernel still
//! names a netdevsim clock as tcsprotocol's judgement expects is tested in
//! the VM, by `tcspecial/tests/kernel-dummies.rs`.
