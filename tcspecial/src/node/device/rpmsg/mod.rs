//! The rpmsg endpoint: a channel to software on another core.
//!
//! **Experimental, and not yet supported.** Run against a pseudo-terminal
//! simulating the channel, and against no remote processor.
//!
//! What Linux gives user space for an rpmsg channel is a character device that
//! carries whole messages: a write is one message to the remote, and a read
//! hands over one message from it. Both directions, so unlike a sample buffer
//! this device can be triggered -- the handler writes a request and the
//! remote answers.
//!
//! The one thing worth doing beyond opening it is checking which channel it
//! is. A node's number is assigned as channels announce themselves, so
//! `/dev/rpmsg0` is whichever came first, and a device set that names a node
//! may be pointed at another core's channel after a change in boot order --
//! the same hazard an I2C stub adapter has. The kernel says what a node is:
//! `/sys/class/rpmsg/<node>/name` holds the service name the remote announced.
//! So the endpoint reads it and refuses a channel that is not the one the file
//! asked for.
//!
//! Where that file does not exist, nothing is refused. A pty simulating the
//! channel has no `sysfs` entry, and neither has an rpmsg device on a kernel
//! that does not publish the name; the check exists to catch a node whose
//! number moved, which only a real rpmsg device can do.

use std::io::{Read, Write};
use std::path::Path;
use tcsos::fs::{File, OpenOptions};
use tcsos::wait::{Ready, Source, Waitable};

use tcsprotocol::{
    node::device::rpmsg::message_bytes, RpmsgConfig, TcsError, TcsResult,
};

use crate::endpoint::{
    wait_for_fds, EndpointReadable, EndpointWaitable, EndpointWritable,
    WaitResult,
};

/// Where the kernel publishes what an rpmsg node is.
///
/// A constant so that a test can look at a tree of its own, as the I2C dummy
/// device's scan does.
const RPMSG_CLASS: &str = "/sys/class/rpmsg";

/// An rpmsg channel, open both ways.
pub struct RpmsgEndpoint {
    /// The handler this endpoint belongs to, as the device configuration
    /// names it.
    what: String,
    file: File,
    /// The greatest number of bytes one message carries, which a write longer
    /// than is refused rather than split.
    room: u32,
}

impl RpmsgEndpoint {
    /// Opens the channel the configuration names, and holds it to the
    /// service it was supposed to be.
    ///
    /// # Arguments
    ///
    /// * `what`   - The handler's name, as the device configuration gives
    ///              it, for the endpoint's messages.
    /// * `config` - The rpmsg configuration: the node's path, the service
    ///              it should be and the greatest message size, if given.
    ///
    /// # Returns
    ///
    /// The endpoint, with the channel open for reading and writing.
    ///
    /// # Errors
    ///
    /// `TcsError::Endpoint` if the node cannot be opened;
    /// `TcsError::Config` if the kernel says it is another service.
    pub fn new(what: &str, config: &RpmsgConfig) -> TcsResult<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&config.path)
            .map_err(|e| {
                TcsError::Endpoint(format!(
                    "{what}: cannot open the rpmsg channel {}: {e}. A node \
                     exists only while the remote has announced its \
                     channel, so one that is not there is commonly a \
                     remote processor that has not been started",
                    config.path
                ))
            })?;
        crate::exclusive::device(what, &config.path, &file)?;

        is_that_service(
            what,
            Path::new(RPMSG_CLASS),
            &config.path,
            &config.service,
        )?;

        Ok(Self {
            what: what.to_string(),
            file,
            room: message_bytes(config.max_message_bytes),
        })
    }

    /// Makes a second endpoint on the same open channel.
    ///
    /// # Returns
    ///
    /// The new endpoint, sharing this one's open file.
    ///
    /// # Errors
    ///
    /// `TcsError::Io` if the file descriptor cannot be duplicated.
    pub fn try_clone(&self) -> TcsResult<Self> {
        Ok(Self {
            what: self.what.clone(),
            file: self.file.try_clone()?,
            room: self.room,
        })
    }
}

/// Holds a node against the service the file said it would be.
///
/// `class` is where the kernel publishes it, given so that a test can hand
/// over a tree of its own. Nothing is refused where the entry is absent; see
/// the module's own note for why.
///
/// # Arguments
///
/// * `what`    - The handler's name, for the error.
/// * `class`   - The directory holding a `<node>/name` file for each node.
/// * `path`    - The node's path, whose last component is the node.
/// * `service` - The service name the configuration says the node has.
///
/// # Errors
///
/// `TcsError::Config` if the node's `name` file can be read and holds,
/// trimmed, a name other than `service`.
fn is_that_service(
    what: &str,
    class: &Path,
    path: &str,
    service: &str,
) -> TcsResult<()> {
    let Some(node) = Path::new(path).file_name() else {
        return Ok(());
    };
    let named = class.join(node).join("name");

    let Ok(announced) = tcsos::fs::read_to_string(&named) else {
        return Ok(());
    };
    let announced = announced.trim();

    if announced != service {
        return Err(TcsError::Config(format!(
            "{what}: {path} is the channel \"{announced}\", not \"{service}\". \
             A node's number is assigned as channels announce themselves, so \
             the node a file names can become another core's channel"
        )));
    }

    Ok(())
}

impl EndpointWaitable for RpmsgEndpoint {
    fn io_source(&self) -> Source {
        self.file.source()
    }

    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointReadable for RpmsgEndpoint {
    /// One message from the remote, or nothing.
    ///
    /// A whole message: the driver hands over one per read and never part of
    /// one, which is why this kind needs no rule for where a read ends.
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize> {
        match self.file.read(buffer) {
            Ok(n) => Ok(n),
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(0),
            Err(e) => Err(TcsError::Io(e)),
        }
    }
}

impl EndpointWritable for RpmsgEndpoint {
    /// One message to the remote.
    ///
    /// Refused rather than split where it will not fit. rpmsg messages go in
    /// buffers the transport fixes the size of and there is no fragmentation,
    /// so the remote would receive the first part and have no way of knowing
    /// the rest was coming. The configuration refuses such a packet size
    /// where the file is read, so what reaches this is a trigger longer than
    /// a message -- the one write a file does not size.
    fn write(&mut self, data: &[u8]) -> TcsResult<usize> {
        if data.len() > self.room as usize {
            return Err(TcsError::Endpoint(format!(
                "{}: {} bytes will not fit in an rpmsg message, which carries \
                 {}, and rpmsg does not fragment",
                self.what,
                data.len(),
                self.room
            )));
        }

        match self.file.write(data) {
            Ok(n) => Ok(n),
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(0),
            Err(e) => Err(TcsError::Io(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A channel that is not there is reported, with the usual cause.
    #[test]
    fn a_channel_that_is_not_there_is_reported() {
        let config = RpmsgConfig {
            path: "/dev/rpmsg-nonesuch".to_string(),
            service: "device".to_string(),
            max_message_bytes: None,
        };

        let said = match RpmsgEndpoint::new("remote", &config) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("this host has a device called rpmsg-nonesuch"),
        };
        assert!(
            said.contains("rpmsg-nonesuch")
                && said.contains("not been started"),
            "the error should name the node and the usual cause: {said}"
        );
    }

    /// A node that is another channel is refused, and the right one is not.
    ///
    /// The whole reason a file states a service name: node numbers are
    /// assigned as channels appear, so the node a set names can become
    /// another core's channel after a change in boot order -- and a handler
    /// would then be exchanging telemetry with the wrong software.
    #[test]
    fn a_node_that_is_another_channel_is_refused() {
        let class = tempfile::tempdir().expect("a class directory");
        let node = class.path().join("rpmsg0");
        tcsos::fs::create_dir(&node).expect("the node's directory");
        tcsos::fs::write(node.join("name"), "device-telemetry\n")
            .expect("what it is");

        is_that_service(
            "remote",
            class.path(),
            "/dev/rpmsg0",
            "device-telemetry",
        )
        .expect("the channel the file asked for");

        let said = match is_that_service(
            "remote",
            class.path(),
            "/dev/rpmsg0",
            "something-else",
        ) {
            Err(e) => format!("{e}"),
            Ok(()) => panic!("the wrong channel was accepted"),
        };
        assert!(
            said.contains("device-telemetry")
                && said.contains("something-else"),
            "the error should name both channels: {said}"
        );
    }

    /// A node the kernel says nothing about is not refused.
    ///
    /// Which is the case a simulated channel is in: a pty has no entry under
    /// /sys/class/rpmsg, and the check exists to catch a node whose number
    /// moved -- something only a real rpmsg device can do.
    #[test]
    fn a_node_the_kernel_says_nothing_about_is_left_alone() {
        let class = tempfile::tempdir().expect("an empty class directory");
        is_that_service("remote", class.path(), "/tmp/a-pty-slave", "device")
            .expect("a simulated device is not a mismatch");
    }

    /// Messages go both ways, and one too large is refused rather than split.
    #[test]
    fn a_channel_carries_messages_both_ways() {
        use std::io::{Read, Write};

        // A pty, which is what the simulator simulates a channel with: two ends
        // of one character device, the slave raw, so the line discipline does
        // not edit the messages -- a channel carries bytes, and a pty starts
        // in canonical mode. The slave is held open for the test, so that the
        // setting stays.
        let (mut master, name) =
            tcsos::linux::pty::open().expect("a pseudo-terminal");
        let slave = tcsos::linux::fs::open_device(
            std::path::Path::new(&name),
            true,
            true,
        )
        .expect("the slave opens");
        tcsos::linux::pty::make_raw(&slave).expect("the slave is raw");

        let mut endpoint = RpmsgEndpoint::new(
            "remote",
            &RpmsgConfig {
                path: name,
                service: "device".to_string(),
                max_message_bytes: Some(16),
            },
        )
        .expect("the channel opens");

        // The handler's message reaches the remote.
        assert_eq!(endpoint.write(b"READ").expect("a message goes out"), 4);
        let mut got = [0u8; 32];
        let read = master.read(&mut got).expect("the remote reads");
        assert!(read >= 4, "the remote got {read} bytes");
        assert_eq!(&got[..4], b"READ");

        // And the remote's answer reaches the handler.
        master.write_all(b"DATA").expect("the remote answers");
        let answered = tcs_testing::read_soon(
            &[endpoint.io_source()],
            tcsos::time::Duration::from_secs(1),
            "the answer",
            || match endpoint.read(&mut got) {
                Ok(0) => None,
                Ok(n) => Some(n),
                Err(e) => panic!("the channel could not be read: {e}"),
            },
        );
        assert_eq!(&got[..answered], b"DATA");

        // A message larger than the transport carries is refused with the
        // reason, rather than being split into two the remote cannot join.
        let said = match endpoint.write(&[0u8; 17]) {
            Err(e) => format!("{e}"),
            Ok(n) => panic!(
                "seventeen bytes went into a sixteen-byte message as {n}"
            ),
        };
        assert!(
            said.contains("does not fragment"),
            "the error should say why it cannot be split: {said}"
        );

        drop(slave);
    }
}
