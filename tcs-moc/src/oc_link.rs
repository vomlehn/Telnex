//! What arrives from a device, as the ground receives it.
//!
//! The MOC commanded devices and asked them what they had moved, and never
//! read a byte of what they sent. Every panel reading was therefore the
//! spacecraft's own account: the statistics it counted and the samples it
//! kept. Those are worth having -- they are what a handler saw -- but they
//! are not evidence that anything reached the ground, and the one reading an
//! operator wants from a device that sends on its own is the data itself.
//!
//! So each device with a ground link gets a listener here, bound where the
//! configuration says the ground's end of that link is --
//! `device_telemetry.dest_base` counted on by the device's id -- which reads
//! what the handler sends and keeps the latest for the panel.
//!
//! It used to say hello first: an empty datagram once a second to the
//! handler's own end, because a handler's OC endpoint learnt where to answer
//! from what arrived there -- `recv_from`, then `send_to` -- and with nobody
//! there it had no peer, so a device's data went into a handler and no
//! further. Repeated once a second because START_DH and STOP_DH rebind that
//! socket and the learnt peer went with it, which made a ground station that
//! said hello once silently cut off.
//!
//! None of that is needed now that both ends of the link are written down:
//! tcspecial sends to the end this binds, from the first datagram, without
//! being told where it is. See `tcspecial::endpoint::bind_oc_pair`.

use tcsos::sync::Arc;

use tcsprotocol::unit::Unit;
use tcsprotocol::{DHSample, Timestamp};

/// What one device last sent to the ground, as the ground received it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrival {
    /// When it arrived here. The ground's clock, and said so: the spacecraft
    /// puts no time in a device datagram, and the panel's other times are
    /// the spacecraft's.
    pub at: Timestamp,
    /// The head of what arrived, kept the way a handler's samples are so that
    /// the panel shows the three lines alike.
    pub data: DHSample,
    /// How many have arrived from this device since the MOC started.
    ///
    /// Counted here because this is what counts them: the panel's other two
    /// lines are what the ground received, and so is this. The count the
    /// panel showed before was the spacecraft's own -- the bytes its handler
    /// had read from the ground, which is the other direction and reads
    /// nought for a device nobody sends to.
    pub packets: u64,
    /// What unit the node this came from sends values in, so that a reading
    /// is shown as the number it is, with its unit, and not as four bytes of
    /// hexadecimal; `None` for a node that does not send values.
    ///
    /// Kept per arrival because it is a property of the node it came from,
    /// and this is where the node is known: the receiving loop has the name
    /// the datagram came from and the configuration to ask about it. The
    /// panel, by then, has a row and a string.
    ///
    /// From the configuration and never from the data. Every four bytes are a
    /// value, so a decision of four characters would be shown as a
    /// number by anything that guessed from the width -- see
    /// `tcsprotocol::graph::units::unit_of`.
    pub unit: Option<Unit>,
    /// What came from a consolidator, as text: each member `input=value`,
    /// one to a line, as `tcsprotocol::consolidation::Layout::write_text`
    /// writes it, and empty for any other node.
    ///
    /// Written as the datum is received, because only then is the whole of
    /// it there: `data` keeps its head alone. Kept here, and written into
    /// again by each arrival, so that the receiving loop allocates nothing
    /// once its text has grown to the longest it has written.
    pub members: String,
    /// What came from a source joined to a terminal with words of its own,
    /// in those words -- `landed`, or a lander's ratings -- as tcs-sim's
    /// panel says what it sent, and empty for any other. Written as the
    /// datum is received, for the reason `members` is.
    pub said: String,
}

impl Arrival {
    /// The two strings a panel shows: when, and what.
    ///
    /// # Returns
    ///
    /// The time of day it arrived, and its data: a consolidation's members
    /// on one line, a space between them; what it said in its terminal's
    /// words; or the data as a number with its unit or as hex.
    pub fn panel_lines(&self) -> (String, String) {
        // A consolidation on the panel's one line, a space between its
        // members; its Configuration shows it a member to a line.
        if !self.members.is_empty() {
            return (self.at.time_of_day(), self.members.replace('\n', " "));
        }
        if !self.said.is_empty() {
            return (self.at.time_of_day(), self.said.clone());
        }
        let (_, data) = self.data.panel_lines_of(self.unit);
        (self.at.time_of_day(), data)
    }
}

/// What every device last sent to the ground, one slot per panel row:
/// watched, so that a test sleeps until a datum has been put in its slot.
pub type Arrivals = Arc<crate::watched::Watched<Vec<Option<Arrival>>>>;

#[cfg(test)]
mod tests {
    use super::*;

    /// What came from a source whose terminal has words is shown in them,
    /// after the time, as tcs-sim shows what it sent.
    #[test]
    fn words_are_shown_in_place_of_the_bytes() {
        let at = Timestamp::at(
            tcsos::time::UNIX_EPOCH + tcsos::time::Duration::from_secs(3661),
        );
        let mut data = DHSample::new();
        data.record(b"1");
        let arrival = Arrival {
            at,
            data,
            packets: 1,
            unit: None,
            members: String::new(),
            said: "landed".to_string(),
        };
        assert_eq!(
            arrival.panel_lines(),
            ("01:01:01".to_string(), "landed".to_string())
        );
    }

    /// What came from a node that sends values is shown as the temperature.
    ///
    /// The reason the arrival carries that fact at all. The same four bytes
    /// are shown as bytes for a node that sends something else, because every
    /// four bytes are a value: the configuration is the only thing that can
    /// tell a reading from a four-character decision, and it is asked where
    /// the datagram is received.
    #[test]
    fn a_reading_is_shown_as_a_temperature() {
        let at = Timestamp::at(
            tcsos::time::UNIX_EPOCH + tcsos::time::Duration::from_secs(3661),
        );
        let mut data = DHSample::new();
        data.record(
            &tcsprotocol::node::vehicle::compute::as_value(
                293.15,
                Unit::Kelvin,
            )
            .expect("a temperature"),
        );

        let arrival = Arrival {
            at,
            data,
            packets: 1,
            unit: Some(Unit::Kelvin),
            members: String::new(),
            said: String::new(),
        };
        assert_eq!(
            arrival.panel_lines(),
            (at.time_of_day(), "293.15 K".to_string())
        );

        // And from a node that does not send values, the bytes.
        let arrival = Arrival {
            at,
            data,
            packets: 1,
            unit: None,
            members: String::new(),
            said: String::new(),
        };
        assert_eq!(
            arrival.panel_lines(),
            (at.time_of_day(), "11 79 1D 30".to_string())
        );
    }

    /// A panel's two lines of an arrival: when it came, and what it was.
    ///
    /// What the ground received, which is the whole of what this module is for:
    /// a node's data reaches the ground through `tcsmoc::gateway`, which is
    /// where the receiving is tested.
    #[test]
    fn an_arrival_says_when_it_came_and_what_it_was() {
        let at = Timestamp::at(
            tcsos::time::UNIX_EPOCH + tcsos::time::Duration::from_secs(3661),
        );
        let mut data = DHSample::new();
        data.record(b"hello");
        let arrival = Arrival {
            at,
            data,
            packets: 7,
            unit: None,
            members: String::new(),
            said: String::new(),
        };

        // The time is the ground's clock, as every time in the window is, and
        // the data is the head of what arrived in hex -- the same way a
        // handler's samples are shown, so that the panel's lines read alike.
        let (when, what) = arrival.panel_lines();
        assert_eq!(when, at.time_of_day());
        assert_eq!(what, "68 65 6C 6C 6F", "{what}");
    }
}
