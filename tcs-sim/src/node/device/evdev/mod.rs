//! The simulation of an event device: a hand controller's absolute axes.
//!
//! Nothing of its own to run yet. Where its node gives a `sim_address`,
//! tcspecial reaches it over UDP there, and the simulator is a UDP device at
//! that address, sending each reading as tcspecial reads one from the device
//! itself: four bytes an axis, signed, most significant first, in the order
//! of the node's `axes` -- see [`crate::node::device::network`]. Where it
//! gives none, it is refused: its dummy device is an event device made
//! through the kernel's `uinput`, which lives only while the program that
//! made it holds it, and making one here, its axes moved from the physical
//! model, is not built yet. See "Evdev Devices: a Joystick" in
//! `docs/tcspecial-design.rst`, and `tcsprotocol::simulable`, which says
//! so for tcs-verify too, and holds the test of it.

#[cfg(test)]
mod tests {
    use tcsprotocol::node::device::evdev::DUMMY_NAME_PREFIX;

    /// tcs-helpers' bin/mkuinput, a shell script and so unable to use the
    /// constant, gives the user the event devices whose names begin as
    /// tcspecial's judgement of a dummy event device says: a device the
    /// script gave away and tcspecial judged a real one, or the other way
    /// round, would be a desk's run that cannot read its stick.
    #[test]
    fn mkuinput_gives_away_the_devices_tcspecial_judges_dummies() {
        let script = tcs_testing::tcs_helpers().join("bin/mkuinput");
        let text = tcsos::fs::read_to_string(&script).unwrap_or_else(|error| {
            panic!(
                "could not read {}: {error}: bring the tcs-helpers checkout \
                 up to date",
                script.display()
            )
        });
        let said = format!("ATTRS{{name}}==\\\"{DUMMY_NAME_PREFIX}*\\\"");
        assert_eq!(
            text.matches(&said).count(),
            1,
            "tcs-helpers' bin/mkuinput should match {said}, as \
             tcsprotocol::node::device::evdev::DUMMY_NAME_PREFIX says"
        );
    }
}
