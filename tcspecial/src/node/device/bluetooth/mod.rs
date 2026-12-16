//! The bluetooth endpoint: one value of a Bluetooth Low Energy sensor,
//! read, notified and written through the attribute protocol over the
//! kernel's Bluetooth sockets.
//!
//! Experimental: tested against a GATT server played over a socket pair by
//! `tcsos::linux::att`'s tests, and against tcs-sim at a `sim_address` by
//! `tests/simulated-devices.rs`; there is no dummy Bluetooth sensor, so the
//! radio path itself is untested here. See "What Is Supported and What Is
//! Experimental" in `docs/tcspecial-design.rst`.
//!
//! As it opens, the adapter is asked for its own address, the sensor is
//! connected to on ATT's channel, the ATT MTU agreed, and the service and
//! characteristic found by their UUIDs; one that does not allow what the
//! node does with it -- read, notify or write -- is refused then. One that
//! notifies has its notifications turned on.
//!
//! A node that reads is read on its schedule, a Read Request and its
//! answer waited for, and is given no descriptor to wait on: the socket is
//! readable when a write's answer arrives, and a node woken for that would
//! be woken for nothing. A node that takes notifications waits on the
//! socket, and takes the newest that has arrived.
//!
//! What reaches the node's moc-in is one Write Request; one made while the
//! last is unanswered is dropped and reported, as a write to a full socket
//! is.
//!
//! Not locked against another tcspecial: the kernel gives the sensor's
//! attribute channel to one socket, and refuses another with `EBUSY`.

use std::sync::Arc;

use log::info;
use tcsos::linux::att::{Att, Duplicates, Error, Sent, Taken, Uuid, Wanted};
use tcsos::linux::bluetooth::{adapter, connect, AddressType, Failure};
use tcsos::wait::{Ready, Source};

use tcsprotocol::node::device::bluetooth::named;
use tcsprotocol::{BluetoothConfig, TcsError, TcsResult};

use crate::endpoint::{
    wait_for_fds, EndpointReadable, EndpointWaitable, EndpointWritable,
    WaitResult,
};

/// A Bluetooth sensor's value, open, as the node's reader.
pub struct BluetoothEndpoint {
    /// The node's name, for the messages.
    what: String,
    /// The characteristic, shared with the writer.
    att: Arc<Att>,
    /// The value as a message names it.
    named: String,
    /// Whether the value is taken as the sensor notifies it.
    notify: bool,
}

/// Says why the sensor could not be reached, in the user's terms.
///
/// # Arguments
///
/// * `what`  - The node's name.
/// * `named` - The value as a message names it.
/// * `doing` - What was being done.
/// * `e`     - What the system said.
///
/// # Returns
///
/// The error.
fn unreached(
    what: &str,
    named: &str,
    doing: &str,
    e: &std::io::Error,
) -> TcsError {
    let why = match Failure::of(e) {
        Failure::NoAdapter => "there is no such adapter: `bluetoothctl list` \
             shows those there are"
            .to_string(),
        Failure::NoBluetooth => "this kernel has no Bluetooth: load its \
             bluetooth module, or build it in"
            .to_string(),
        Failure::Busy => "another program holds the sensor's attribute \
             channel, commonly bluetoothd connected to it: disconnect it \
             with `bluetoothctl disconnect` and the address, or stop \
             bluetoothd connecting to it"
            .to_string(),
        Failure::NoAnswer => "the sensor did not answer: check it is \
             advertising and in range, and that address_type is right, \
             which `btmgmt find` shows"
            .to_string(),
        Failure::NotPermitted => {
            format!("{e}: the user tcspecial runs as may not use the adapter")
        }
        Failure::Other => format!("{e}"),
    };
    TcsError::Endpoint(format!("{what}: cannot {doing} {named}: {why}"))
}

impl BluetoothEndpoint {
    /// Connects to the sensor and opens its value.
    ///
    /// # Arguments
    ///
    /// * `what`   - The node's name, for the messages.
    /// * `config` - The sensor and its value, and whether the node reads
    ///              and writes it.
    ///
    /// # Returns
    ///
    /// The endpoint.
    ///
    /// # Errors
    ///
    /// Why the adapter, the sensor or its value could not be had, or the
    /// value does not allow what the node does with it.
    pub fn new(what: &str, config: &BluetoothConfig) -> TcsResult<Self> {
        let named = named(config);
        let (up, local) = adapter(&config.adapter)
            .map_err(|e| unreached(what, &named, "ask the adapter for", &e))?;
        if !up {
            return Err(TcsError::Endpoint(format!(
                "{what}: the adapter {} is down, so {named} cannot be \
                 reached: bring it up, with `bluetoothctl power on`",
                config.adapter
            )));
        }
        let kind = if config.random {
            AddressType::Random
        } else {
            AddressType::Public
        };
        let socket = connect(&local, &config.address, kind)
            .map_err(|e| unreached(what, &named, "connect to", &e))?;
        let wanted = Wanted {
            service: Uuid(config.service),
            characteristic: Uuid(config.characteristic),
            duplicates: match config.duplicates {
                tcsprotocol::node::device::bluetooth::Duplicates::Refuse => {
                    Duplicates::Refuse
                }
                tcsprotocol::node::device::bluetooth::Duplicates::First => {
                    Duplicates::First
                }
            },
            read: config.read,
            notify: config.notify,
            write: config.write,
        };
        let att = Att::open(socket, &wanted).map_err(|e| {
            TcsError::Endpoint(format!("{what}: cannot open {named}: {e}"))
        })?;
        info!(
            "{what}: {named}, its value at handle {:#06x}, {}; ATT MTU {}",
            att.value_handle(),
            if config.notify { "notified" } else { "read" },
            att.mtu()
        );
        Ok(Self {
            what: what.to_string(),
            att: Arc::new(att),
            named,
            notify: config.notify,
        })
    }

    /// The node's writer, sharing the connection.
    ///
    /// # Returns
    ///
    /// The writer.
    pub fn writer(&self) -> BluetoothWriter {
        BluetoothWriter {
            what: self.what.clone(),
            att: self.att.clone(),
            named: self.named.clone(),
        }
    }
}

impl EndpointWaitable for BluetoothEndpoint {
    /// The socket, for a node that takes notifications; nothing, for one
    /// that is read on its schedule: see the module's comment.
    fn io_source(&self) -> Source {
        if self.notify {
            self.att.source()
        } else {
            Source::NONE
        }
    }

    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointReadable for BluetoothEndpoint {
    /// The value: read and its answer waited for, or the newest
    /// notification, nothing where none has come.
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize> {
        match self.att.take(buffer) {
            Ok(Taken::Bytes(n)) => Ok(n),
            Ok(Taken::Nothing) => Ok(0),
            Err(e) => Err(said(&self.what, "read", &self.named, &e)),
        }
    }
}

/// A Bluetooth sensor's value, as the node's writer.
pub struct BluetoothWriter {
    /// The node's name, for the messages.
    what: String,
    /// The characteristic, shared with the reader.
    att: Arc<Att>,
    /// The value as a message names it.
    named: String,
}

impl EndpointWaitable for BluetoothWriter {
    /// Nothing to wait on: a write is made at once or dropped.
    fn io_source(&self) -> Source {
        Source::NONE
    }

    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointWritable for BluetoothWriter {
    /// One Write Request; nought, a write dropped, while the last is
    /// unanswered or a read is being made.
    fn write(&mut self, data: &[u8]) -> TcsResult<usize> {
        match self.att.write(data) {
            Ok(Sent::Sent) => Ok(data.len()),
            Ok(Sent::Busy) => Ok(0),
            Err(e) => Err(said(&self.what, "write", &self.named, &e)),
        }
    }
}

/// Says why a read or a write failed.
///
/// # Arguments
///
/// * `what`  - The node's name.
/// * `doing` - `read` or `write`.
/// * `named` - The value as a message names it.
/// * `e`     - What went wrong.
///
/// # Returns
///
/// The error.
fn said(what: &str, doing: &str, named: &str, e: &Error) -> TcsError {
    TcsError::Endpoint(format!("{what}: the {doing} of {named} failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An adapter that is not there is said, naming the value and how to
    /// see the adapters there are.
    #[test]
    fn an_adapter_that_is_not_there_is_reported() {
        let config = BluetoothConfig {
            adapter: "hci999".to_string(),
            address: [0xc4, 0x7c, 0x8d, 0x6a, 0x3e, 0x91],
            random: false,
            service: [0; 16],
            characteristic: [1; 16],
            notify: false,
            duplicates:
                tcsprotocol::node::device::bluetooth::Duplicates::Refuse,
            read: true,
            write: false,
        };
        let said = match BluetoothEndpoint::new("thermometer", &config) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("hci999 opened"),
        };
        assert!(said.contains("thermometer"), "{said}");
        assert!(said.contains("C4:7C:8D:6A:3E:91"), "{said}");
        assert!(
            said.contains("bluetoothctl list")
                || said.contains("no Bluetooth")
                || said.contains("may not use"),
            "{said}"
        );
    }
}
