//! Which kind of interface a device has: one it sends on by itself, or one
//! that has nothing on it until the vehicle reads.
//!
//! The one table that says which, as the design asks: it is a property of the
//! node's type and not a thing for a file to state, since a device that said
//! it originated nothing while sitting on a socket would be a file disagreeing
//! with the interface it names.
//!
//! What it decides is what a timer drives. For a part that originates
//! nothing -- a register on a bus, a device file, a peripheral on a clocked
//! link -- nothing arrives unless the vehicle reads, so a timer drives the
//! read, or, for one that is asked, the whole exchange: ask, wait, read. For a
//! part that sends -- a socket, a line, a channel, a set of discrete lines --
//! data arrives when it arrives and is taken as it does; a timer drives at
//! most the asking.

/// Whether a device of this type puts data on its interface by itself.
///
/// `false` for the types whose data is there only because the vehicle read
/// it: `i2c` and `spi`, where the vehicle clocks the bus, and the
/// temperature sensors that are reached as they are, `device-file`,
/// where a read is what produces the bytes, `evdev`, whose axes are
/// read as they stand, a sample, the events the device queues being left
/// unread, `phc`, a clock read when it is asked, and `v4l2`, whose newest
/// frame is taken when it is asked, older ones given back unread, and
/// `bluetooth`, whose value is read when it is asked unless it is notified,
/// which only the node says: see [`node_sends`]. `true` for everything
/// else a
/// device can be: a socket, a serial or HDLC line, a CAN bus, an rpmsg
/// channel, an IIO buffer, GPIO lines, and a program.
///
/// A type this table does not know is taken to send: data that arrives is
/// taken as it arrives, which is the safer of the two for a part nobody has
/// described -- it is never asked to do more than it was.
///
/// # Arguments
///
/// * `node_type` - The device's type, as a configuration spells it.
///
/// # Returns
///
/// Whether data arrives from it without the vehicle reading it.
pub fn sends(node_type: &str) -> bool {
    !matches!(
        node_type,
        "i2c"
            | "spi"
            | "i2c_tmass"
            | "spi_tmass"
            | "device-file"
            | "evdev"
            | "phc"
            | "v4l2"
            | "bluetooth"
    )
}

/// Whether this node's device puts data on its interface by itself: as
/// [`sends`] says of its type, but for a `bluetooth` node, whose
/// characteristic is read when asked and sends only where the node takes
/// its notifications, with `notify: true`.
///
/// The one statement of which nodes are polled and which are heard, read
/// by the check of a configuration and aboard to pace a node.
///
/// # Arguments
///
/// * `node` - The node.
///
/// # Returns
///
/// Whether data arrives from it without the vehicle reading it.
pub fn node_sends(node: &crate::graph::Node) -> bool {
    match node.node_type.as_str() {
        "bluetooth" => crate::node::device::bluetooth::notifies(node),
        other => sends(other),
    }
}

/// Whether a datagram device is the end that speaks first, and so the end
/// that reaches out to the address its node states rather than the end
/// that waits there.
///
/// A datagram connect sends nothing, so one end has to speak before the
/// other knows where it is, and the end that speaks first is the one that
/// is not found. A device that is read and not asked produces data because
/// it is running, so it speaks first: the vehicle waits at the address and
/// learns where the device is from what arrives. Any other device is
/// spoken to first -- one that is asked hears its trigger, one that is only
/// driven hears what the vehicle decided -- so it waits at the address and
/// the vehicle sends there from a socket of its own, which is where any
/// answer comes back to.
///
/// The one statement of the rule, read aboard to open the socket, by the
/// simulator to simulate the device, and by the check that refuses an init
/// with nowhere to go.
pub fn speaks_first(read: bool, asked: bool) -> bool {
    read && !asked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a device that is read and nothing asks speaks first.
    #[test]
    fn a_device_speaks_first_only_where_nothing_speaks_to_it() {
        assert!(speaks_first(true, false), "a sensor that sends");
        assert!(!speaks_first(true, true), "a sensor that is asked");
        assert!(!speaks_first(false, false), "a heater");
    }

    /// The parts that originate nothing are the clocked buses and a file.
    #[test]
    fn only_a_bus_a_file_and_an_event_device_originate_nothing() {
        for quiet in [
            "i2c",
            "spi",
            "i2c_tmass",
            "spi_tmass",
            "device-file",
            "evdev",
            "phc",
            "v4l2",
            "bluetooth",
        ] {
            assert!(!sends(quiet), "{quiet}");
        }
        for talking in [
            "network",
            "serial",
            "hdlc",
            "can",
            "rpmsg",
            "iio",
            "usb",
            "gpio_in",
            "gpio_out",
            "gpio_inout",
            "app_dev",
            "app_all_dev",
        ] {
            assert!(sends(talking), "{talking}");
        }
    }
}
