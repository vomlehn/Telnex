//! A rectangular wave: a function generator, which takes nothing and sends
//! the value its settings give for the moment it is read.
//!
//! The settings and the arithmetic are tcsprotocol's,
//! `tcsprotocol::node::vehicle::compute::rectangular_wave`, the one
//! statement of them; this is the port the scheduler reads.

use tcsos::time::Instant;

use tcsprotocol::graph::Node;

use crate::runtime::fabric::{Arriving, Port, Taken};

/// A rectangular wave: a function generator, which takes nothing and sends
/// the value its settings give for the moment it is read.
///
/// Read like a device nothing asks, by the scheduler, on its
/// `polling_interval` or with its group: see `system::is_polled`. What the value
/// is at an instant is tcsprotocol's
/// [`RectangularWaveParams::value_at`](tcsprotocol::node::vehicle::compute::RectangularWaveParams::value_at),
/// the one statement of it, counted from when the port opened on the
/// monotonic clock, which nothing from the ground can move. A read is
/// arithmetic and allocates nothing.
#[derive(Debug)]
pub struct RectangularWavePort {
    /// The node's name in the configuration, which every complaint names.
    what: String,
    /// Its settings, read and checked.
    wave: tcsprotocol::node::vehicle::compute::RectangularWaveParams,
    /// When it opened, which the wave's time is counted from.
    opened: Instant,
}

impl RectangularWavePort {
    /// Opens a rectangular wave from its node.
    ///
    /// # Arguments
    ///
    /// * `node`   - The compute node, whose attributes are its settings.
    /// * `opened` - Now, which its time is counted from.
    ///
    /// # Returns
    ///
    /// The port.
    ///
    /// # Errors
    ///
    /// The settings' fault, naming the node, which `Graph::check` has
    /// already refused a configuration for: asked again because what is
    /// built here is what runs.
    pub fn of(node: &Node, opened: Instant) -> Result<Self, String> {
        use tcsprotocol::node::vehicle::compute::{params_of, Computation};
        match params_of(&node.name, &node.attributes)? {
            Computation::RectangularWave(wave) => Ok(Self {
                what: node.name.clone(),
                wave,
                opened,
            }),
            other => Err(format!(
                "\"{}\" ({}) is not a rectangular wave",
                node.name,
                other.function()
            )),
        }
    }
}

impl Port for RectangularWavePort {
    /// The value at this instant, as its type is sent.
    fn take(&mut self, buffer: &mut [u8]) -> Result<Taken, String> {
        let width = self.wave.sends.width().unwrap_or(1);
        if buffer.len() < width {
            return Err(format!(
                "\"{}\" (rectangular_wave) sends {width} bytes, and there \
                 is room for {}",
                self.what,
                buffer.len()
            ));
        }
        let value = self.wave.value_at(self.opened.elapsed());
        Ok(Taken::of(self.wave.write(value, buffer)))
    }

    /// Nothing may arrive at it, which `Graph::check` has refused a
    /// configuration for: refused again here all the same.
    fn give(
        &mut self,
        _arriving: Arriving<'_>,
        _data: &[u8],
    ) -> Result<(), String> {
        Err(format!(
            "\"{}\" is a rectangular wave, which takes nothing",
            self.what
        ))
    }

    fn accepts(&self) -> bool {
        false
    }
}
