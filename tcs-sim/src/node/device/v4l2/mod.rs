//! The simulation of a camera.
//!
//! Nothing of its own to run. Where its node gives a `sim_address`,
//! tcspecial reaches it over UDP there, and the simulator is a UDP device at
//! that address, sending each frame as tcspecial reads one from the camera
//! itself: the frame's bytes as the device gives them, at most 32 KiB --
//! see [`crate::node::device::network`]. Where it gives none, it is
//! refused: its dummy device is one of vivid's, the kernel's virtual video
//! driver, which root makes and whose frames are the kernel's test
//! patterns, so tcs-sim could give it no frame to show. See "V4l2 Devices:
//! a Camera" in `docs/tcspecial-design.rst`, and `tcsprotocol::simulable`,
//! which says so for tcs-verify too, and holds the test of it. That the
//! kernel still names a vivid device as tcsprotocol's judgement expects is
//! tested in the VM, by `tcspecial/tests/kernel-dummies.rs`.
