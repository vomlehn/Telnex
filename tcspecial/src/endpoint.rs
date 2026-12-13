//! Endpoints: what a data handler does its I/O on.
//!
//! An endpoint is one end of a path a data handler's data travels. A handler
//! has two of them -- the OC side and the device side -- and what an
//! endpoint is made of depends on what is at the far end: a datagram socket
//! for a UDP address, a stream for a TCP one, an open file for a device.
//!
//! This module is what the rest of tcspecial sees of all of them: the three
//! traits every endpoint satisfies, the waiting they share, and the factories
//! that open whichever kind a configuration asks for. Each kind itself lives
//! in a file of its own, since they have nothing in common but these traits:
//!
//! * [`crate::node::device::network::udp`] -- datagram sockets
//! * [`crate::node::device::network::tcp`] -- stream sockets
//! * [`crate::node::device::network::raw`] -- raw IP sockets
//! * [`crate::node::device::device_file`] -- device files
//! * [`crate::node::device::network`] -- the address family, socket type and
//!   protocol tables the two socket kinds draw on

use tcsos::time::Instant;
use tcsos::wait::{Ready, Source, Watch};
use tcsprotocol::graph::terminals::Stream;
use tcsprotocol::{
    EndpointConfig, NetworkConfig, NetworkProtocol, SendsFrom, TcsError,
    TcsResult,
};

#[cfg(feature = "can")]
use crate::node::device::can::CanEndpoint;
#[cfg(feature = "device-file")]
use crate::node::device::device_file::DeviceFileEndpoint;
#[cfg(feature = "evdev")]
use crate::node::device::evdev::EvdevEndpoint;
#[cfg(any(
    feature = "gpio_in",
    feature = "gpio_out",
    feature = "gpio_inout"
))]
use crate::node::device::gpio::GpioEndpoint;
#[cfg(feature = "hdlc")]
use crate::node::device::hdlc::HdlcEndpoint;
#[cfg(feature = "i2c")]
use crate::node::device::i2c::I2cEndpoint;
#[cfg(feature = "iio")]
use crate::node::device::iio::IioEndpoint;
#[cfg(feature = "raw")]
use crate::node::device::network::raw::RawEndpoint;
use crate::node::device::network::tcp::TcpEndpoint;
use crate::node::device::network::udp::UdpEndpoint;
#[cfg(target_os = "linux")]
use crate::node::device::network::unix::{
    UnixDatagramEndpoint, UnixStreamEndpoint,
};
#[cfg(feature = "phc")]
use crate::node::device::phc::PhcEndpoint;
#[cfg(feature = "rpmsg")]
use crate::node::device::rpmsg::RpmsgEndpoint;
#[cfg(feature = "serial")]
use crate::node::device::serial::SerialEndpoint;
#[cfg(feature = "spi")]
use crate::node::device::spi::SpiEndpoint;
#[cfg(feature = "usb")]
use crate::node::device::usb::UsbEndpoint;
#[cfg(feature = "v4l2")]
use crate::node::device::v4l2::V4l2Endpoint;

/// An open refused because this build does not contain the type.
///
/// In the words the load uses: see
/// [`tcsprotocol::graph::built::not_built_message`]. Only a build that
/// leaves a type out can reach it.
#[allow(dead_code)]
fn not_built(what: &str, node_type: &str) -> TcsError {
    TcsError::Config(tcsprotocol::graph::built::not_built_message(
        what, node_type,
    ))
}

/// Says what could not be bound, and what that usually means.
///
/// A bare io::Error carries the kind and nothing else, so the whole of what a
/// reader got was "Address already in use (os error 98)" -- not which address,
/// and no hint that the usual cause is a second copy of the program. Both ends
/// of a data handler bind an address too, so this is used for all of them.
///
/// # Arguments
///
/// * `what` - What the address was to be listened on for, as it is named to
///            the reader.
/// * `addr` - The address that could not be bound.
/// * `e`    - What binding it failed with.
///
/// # Returns
///
/// A `TcsError::Config` naming `what` and `addr`, which for an address in
/// use says what most often holds it.
pub fn bind_failed(what: &str, addr: &str, e: std::io::Error) -> TcsError {
    if e.kind() == std::io::ErrorKind::AddrInUse {
        TcsError::Config(format!(
            "cannot listen on {addr} for the {what}: address already in use. \
             Something else holds it -- most often another tcspecial, or a \
             tcs-moc that starts one of its own"
        ))
    } else {
        TcsError::Config(format!("cannot listen on {addr} for the {what}: {e}"))
    }
}

/// Trait for endpoints that can wait for events
pub trait EndpointWaitable {
    /// Gets what the endpoint's I/O is waited on through.
    ///
    /// # Returns
    ///
    /// The source of the endpoint's I/O, which it still owns.
    fn io_source(&self) -> Source;

    /// Waits for an event on this endpoint or on the command pipe.
    ///
    /// # Arguments
    ///
    /// * `cmd`        - The command wakeup's source.
    /// * `timeout_ms` - How long to wait, in milliseconds; negative for ever.
    ///
    /// # Returns
    ///
    /// Which of the two is ready, or that the wait timed out.
    ///
    /// # Errors
    ///
    /// `TcsError::Io` where the wait itself fails.
    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult>;
}

/// Result of waiting for an event
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitResult {
    /// I/O is ready
    IoReady,
    /// Command is pending
    CommandPending,
    /// Both I/O and command are ready
    Both,
    /// Timeout occurred
    Timeout,
    /// Error occurred
    Error,
}

/// Trait for readable endpoints
pub trait EndpointReadable: EndpointWaitable {
    /// Reads data from the endpoint.
    ///
    /// # Arguments
    ///
    /// * `buffer` - Where the data is put.
    ///
    /// # Returns
    ///
    /// How many bytes were put in `buffer`.
    ///
    /// # Errors
    ///
    /// What the endpoint failed with.
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize>;

    /// How many datagrams were turned away as a stranger's since this was
    /// last asked, and start counting again.
    ///
    /// A datagram socket that knows where its device is reads only what
    /// comes from there: anything else that can reach the port would
    /// otherwise be handed on as the device's reading, which nothing
    /// downstream could tell from the real one. Turned away and counted
    /// rather than reported as a failed read, because each failure is a line
    /// in the log, and a stranger sending a thousand datagrams would be a
    /// thousand lines and a thousand messages made in the loop. Nought for
    /// every endpoint
    /// that has nobody to turn away, which is what the default is.
    fn strangers(&mut self) -> u64 {
        0
    }

    /// Whether a read now would find something whatever its descriptor
    /// says: an endpoint that makes what it reports by the clock rather than
    /// being sent it -- a set of lines reported for their levels every
    /// interval -- has a report due that no descriptor announces. False for
    /// every endpoint whose data arrives, which is what the default is.
    fn due(&self) -> bool {
        false
    }

    /// When [`EndpointReadable::due`] next becomes true by the clock, so
    /// that whatever waits on the endpoint can wake then: a time already
    /// past where it is true now. `None` for an endpoint whose data arrives,
    /// which is what the default is.
    fn due_at(&self) -> Option<Instant> {
        None
    }

    /// Which stream the last read's data is on, where the endpoint says.
    ///
    /// An endpoint with one source terminal leaves it to the link, which is
    /// every one of them but a set of lines both watched and driven: what it
    /// watched goes groundward and what it was told to drive is passed on
    /// vehicleward, and a datum sent down the other's links would be a
    /// reading sent out as a command. `None`, the default, is no opinion.
    fn stream(&self) -> Option<Stream> {
        None
    }
}

/// The most datagrams one read turns away before it gives up for the pass.
///
/// A bound on the work a flood of strangers can make a read do: the rest
/// wait for the next pass, and the device's own datagrams with them, which
/// is a device late by a pass rather than a vehicle that stops passing.
pub(crate) const STRANGERS_PER_READ: usize = 16;

/// Trait for writable endpoints
pub trait EndpointWritable: EndpointWaitable {
    /// Writes data to the endpoint.
    ///
    /// # Arguments
    ///
    /// * `data` - The data to write.
    ///
    /// # Returns
    ///
    /// How many bytes of `data` were written.
    ///
    /// # Errors
    ///
    /// What the endpoint failed with.
    fn write(&mut self, data: &[u8]) -> TcsResult<usize>;
}

/// What a stream whose far end has closed it fails a read with.
///
/// A stream's end reads as nought bytes, which is what nothing to say is
/// everywhere else here: told apart where it is read, or a device that has
/// gone would look like one that is quiet, and a wait on it would end at once
/// for ever.
///
/// # Returns
///
/// The error, of kind `UnexpectedEof`, which `EndpointPort` knows it by.
pub(crate) fn far_end_closed() -> TcsError {
    TcsError::Io(std::io::Error::new(
        std::io::ErrorKind::UnexpectedEof,
        "the far end closed the connection",
    ))
}

/// Waits for either the endpoint or the command pipe to have something.
///
/// Shared by every kind of endpoint: what differs between them is what
/// the source is of, not how it is waited on.
///
/// # Arguments
///
/// * `io`         - The endpoint's source, which must stay open for the
///                  call.
/// * `cmd`        - The command wakeup's source, waited on for input; it
///                  too must stay open.
/// * `io_events`  - What to wait for on `io`.
/// * `timeout_ms` - How long to wait, in milliseconds; negative for ever.
///
/// # Returns
///
/// Which of the two is ready; `WaitResult::Timeout` where neither became
/// ready in time, and `WaitResult::Error` where the wait woke for something
/// that was neither, such as a hang-up or an error on `io`.
///
/// # Errors
///
/// `TcsError::Io` where the wait fails.
pub(crate) fn wait_for_fds(
    io: Source,
    cmd: Source,
    io_events: Ready,
    timeout_ms: i32,
) -> TcsResult<WaitResult> {
    let mut set = [Watch::new(io, io_events), Watch::new(cmd, Ready::READ)];

    match tcsos::wait::wait_ms(&mut set, timeout_ms) {
        Ok(0) => Ok(WaitResult::Timeout),
        Ok(_) => {
            let io_ready = (set[0].got.read && io_events.read)
                || (set[0].got.write && io_events.write);
            let cmd_ready = set[1].got.read;

            match (io_ready, cmd_ready) {
                (true, true) => Ok(WaitResult::Both),
                (true, false) => Ok(WaitResult::IoReady),
                (false, true) => Ok(WaitResult::CommandPending),
                (false, false) => Ok(WaitResult::Error),
            }
        }
        Err(e) => Err(TcsError::Io(e)),
    }
}

/// Opens a device's ground link: bound here, sending where the file says.
///
/// The one link in tcspecial whose far end is written down -- `ground` is
/// `device_telemetry.dest_base` counted on by the device's id, which is what
/// the MOC binds -- so this sends there rather than waiting to be spoken to.
///
/// Always UDP: that is what the link between a handler and the ground is. A
/// configuration that said otherwise would be refused where it is read.
///
/// `ground` absent is a device converted on its own, with no `tcspecial`
/// section to count from; such a handler cannot be started, and this is here
/// rather than refusing so that the one place that says so is
/// `start_handler`.
///
/// # Arguments
///
/// * `what`   - What the link is for, as errors name it.
/// * `oc`     - The address to bind, this end of the link.
/// * `ground` - Where the ground is, which is sent to; `None` for a device
///              with no `tcspecial` section to count it from.
///
/// # Returns
///
/// The reader and the writer, the writer a duplicate of the reader.
///
/// # Errors
///
/// What opening or duplicating the socket failed with: see
/// [`bind_failed`] for an address that cannot be bound.
pub fn bind_oc_pair(
    what: &str,
    oc: &NetworkConfig,
    ground: Option<&NetworkConfig>,
) -> TcsResult<(
    Box<dyn EndpointReadable + Send>,
    Box<dyn EndpointWritable + Send>,
)> {
    let reader = match ground {
        Some(ground) => UdpEndpoint::sending_to(what, oc, ground)?,
        None => UdpEndpoint::new(what, oc)?,
    };
    let writer = reader.try_clone()?;
    Ok((Box::new(reader), Box::new(writer)))
}

/// Opens a reader and a writer that wait at one endpoint, opened once.
///
/// For the OC side of a data handler, which the ground sends to at an address
/// it was told, so this end binds. See [`connect_endpoint_pair`] for the
/// device side, which reaches out instead.
///
/// A conduit pair needs both ends of the same endpoint: one conduit reads it
/// and the other writes it. Calling the two single factories for one
/// configuration opens it twice, which a network address does not allow --
/// `UdpSocket::bind` and `TcpListener::bind` both fail with `AddrInUse` the
/// second time -- so the endpoint is opened once here and the second handle is
/// a duplicate of the first.
///
/// # Arguments
///
/// * `what`   - What the endpoint is for, as errors name it.
/// * `config` - The endpoint to open.
///
/// # Returns
///
/// The reader and the writer, the writer a duplicate of the reader.
///
/// # Errors
///
/// What opening or duplicating the endpoint failed with, and
/// `TcsError::Config` for a network protocol this cannot bind or a type
/// this build does not contain.
pub fn bind_endpoint_pair(
    what: &str,
    config: &EndpointConfig,
) -> TcsResult<(
    Box<dyn EndpointReadable + Send>,
    Box<dyn EndpointWritable + Send>,
)> {
    match config {
        EndpointConfig::Network(net_config) => match net_config.protocol {
            NetworkProtocol::Udp => {
                let reader = UdpEndpoint::new(what, net_config)?;
                let writer = reader.try_clone()?;
                Ok((Box::new(reader), Box::new(writer)))
            }
            NetworkProtocol::Tcp => {
                let reader = TcpEndpoint::new_server(what, net_config)?;
                let writer = reader.try_clone()?;
                Ok((Box::new(reader), Box::new(writer)))
            }
            #[cfg(feature = "raw")]
            NetworkProtocol::Raw(_) => {
                let reader = RawEndpoint::connect(what, net_config)?;
                let writer = reader.try_clone()?;
                Ok((Box::new(reader), Box::new(writer)))
            }
            #[cfg(not(feature = "raw"))]
            NetworkProtocol::Raw(_) => Err(not_built(what, tcsprotocol::RAW)),
            _ => Err(TcsError::Config(
                "Unsupported network protocol".to_string(),
            )),
        },
        #[cfg(feature = "device-file")]
        EndpointConfig::DeviceFile(dev_config) => {
            let reader = DeviceFileEndpoint::new(what, dev_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // Each of these is a device file with terms of its own, applied when
        // it is opened: see the file for the kind. The duplicate carries what
        // was set rather than setting it again.
        #[cfg(feature = "serial")]
        EndpointConfig::Serial(serial_config) => {
            let reader = SerialEndpoint::new(what, serial_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        #[cfg(feature = "i2c")]
        EndpointConfig::I2c(i2c_config) => {
            let reader = I2cEndpoint::new(what, i2c_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        #[cfg(feature = "spi")]
        EndpointConfig::Spi(spi_config) => {
            let reader = SpiEndpoint::new(what, spi_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A sensor on a thermal mass is opened as the device on its bus is:
        // see node::device::i2c_tmass.
        #[cfg(feature = "i2c_tmass")]
        EndpointConfig::I2cTmass(i2c_config) => {
            let reader = I2cEndpoint::new(what, i2c_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        #[cfg(feature = "spi_tmass")]
        EndpointConfig::SpiTmass(spi_config) => {
            let reader = SpiEndpoint::new(what, spi_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A CAN controller is an interface rather than a file, so this is a
        // socket -- but one socket, shared by the pair, as a device file is:
        // a second socket on the bus would be a second member of it with a
        // filter of its own. Neither bound to an address nor connected to
        // one, so both factories do the same thing with it.
        #[cfg(feature = "can")]
        EndpointConfig::Can(can_config) => {
            let reader = CanEndpoint::new(what, can_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A sensor's buffer: opened and read, and the writer it is paired
        // with has nothing to write. See endpoint_iio.
        #[cfg(feature = "iio")]
        EndpointConfig::Iio(iio_config) => {
            let reader = IioEndpoint::new(what, iio_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A hand controller's axes: opened, checked and read, and the
        // writer it is paired with has nothing to write. See
        // node::device::evdev.
        #[cfg(feature = "evdev")]
        EndpointConfig::Evdev(evdev_config) => {
            let reader = EvdevEndpoint::new(what, evdev_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A PTP hardware clock: opened, its way of being read found and
        // logged, and read; the writer it is paired with has nothing to
        // write. See node::device::phc.
        #[cfg(feature = "phc")]
        EndpointConfig::Phc(phc_config) => {
            let reader = PhcEndpoint::new(what, phc_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A camera: opened, its frame set and its buffers mapped, and the
        // newest frame taken at each read; the writer it is paired with has
        // nothing to write. See node::device::v4l2.
        #[cfg(feature = "v4l2")]
        EndpointConfig::V4l2(v4l2_config) => {
            let reader = V4l2Endpoint::new(what, v4l2_config)?;
            let writer = reader.writer()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A vendor-specific USB device: found by its IDs, its interfaces
        // claimed, and its IN endpoint read; the writer shares the device,
        // and sends through its OUT endpoint. See node::device::usb.
        #[cfg(feature = "usb")]
        EndpointConfig::Usb(usb_config) => {
            let reader = UsbEndpoint::new(what, usb_config)?;
            let writer = reader.writer();
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A channel to another core: a character device carrying whole
        // messages both ways. See endpoint_rpmsg.
        #[cfg(feature = "rpmsg")]
        EndpointConfig::Rpmsg(rpmsg_config) => {
            let reader = RpmsgEndpoint::new(what, rpmsg_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // Discrete lines, watched for changes or driven: the request is made
        // once and the pair shares its descriptor, the kernel giving a line
        // to one request at a time, and what one half is told the other
        // reports -- a report asked for, a value passed on. See node/gpio.
        #[cfg(any(
            feature = "gpio_in",
            feature = "gpio_out",
            feature = "gpio_inout"
        ))]
        EndpointConfig::Gpio(gpio_config) => {
            let reader = GpioEndpoint::new(what, gpio_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A synchronous line, which the kernel drives as a network interface:
        // the line is set up once and the pair shares the socket its frames
        // come and go on. See node/hdlc.
        #[cfg(feature = "hdlc")]
        EndpointConfig::Hdlc(hdlc_config) => {
            let reader = HdlcEndpoint::new(what, hdlc_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A type this build does not contain. A configuration with one is
        // refused as it is loaded, so this is reached only by an open nothing
        // checked first; it says what the load would have. Unreachable in a
        // build with every type, which is what the allow is for.
        #[allow(unreachable_patterns)]
        other => Err(not_built(what, other.kind().spelling())),
    }
}

/// Opens a reader and a writer for a device that is spoken to first, once.
///
/// For what the arrangement below cannot serve. A UDP device that speaks first
/// is reached by binding its address and waiting to hear from it, and a device
/// that is spoken to first has nothing to say until it is -- so the wait would
/// never end and every write would be refused for want of a peer. A heater is
/// such a device, and so is a valve: the vehicle decides and the actuator
/// obeys. So is a sensor that is asked: the trigger is the first word.
/// [`tcsprotocol::graph::interface::speaks_first`] says which devices
/// these are.
///
/// So this sends where the node says the device is, and binds a port of its
/// own that nothing has to find, which is where an answer comes back to. See
/// [`UdpEndpoint::reaching`].
///
/// A Unix datagram device has the same shape and is reached the same way:
/// see [`UnixDatagramEndpoint::reaching`]. Its socket is bound to a name the
/// kernel chooses, outside the filesystem, so that an answer has somewhere to
/// come back to and nothing is left behind when the node goes.
///
/// Nothing else differs. A TCP or Unix stream device is connected to
/// whichever way it is used, a device is opened, and both work as well
/// written as read, so for anything else this is [`connect_endpoint_pair`].
///
/// # Arguments
///
/// * `what`   - What the endpoint is for, as errors name it.
/// * `config` - The endpoint to open.
///
/// # Returns
///
/// The reader and the writer, the writer a duplicate of the reader.
///
/// # Errors
///
/// What opening or duplicating the endpoint failed with, as for
/// [`connect_endpoint_pair`].
pub fn reaching_endpoint_pair(
    what: &str,
    config: &EndpointConfig,
) -> TcsResult<(
    Box<dyn EndpointReadable + Send>,
    Box<dyn EndpointWritable + Send>,
)> {
    match config {
        EndpointConfig::Network(net_config)
            if net_config.protocol == NetworkProtocol::Udp =>
        {
            let reader = UdpEndpoint::reaching(what, net_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        #[cfg(target_os = "linux")]
        EndpointConfig::Network(net_config)
            if net_config.protocol == NetworkProtocol::UnixDgram =>
        {
            let reader = UnixDatagramEndpoint::reaching(what, net_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        _ => connect_endpoint_pair(what, config),
    }
}

/// Opens a reader and a writer for the device side of a data handler, once.
///
/// Which end waits at the configured address depends on the protocol, and it
/// follows from which end can speak first.
///
/// A TCP device listens and the handler connects to it: the device is what
/// exists at an address, and a stream has to be accepted before anything can
/// be sent either way. A UDP device cannot be reached that way, because a
/// UDP connect sends nothing: a device bound at that address would hear
/// nothing and -- producing data because it is running rather than because it
/// was asked -- would have nowhere to send it. So for UDP the handler binds
/// the address and the device reaches out to it, and the handler learns
/// where its device is from the first packet that arrives -- for a device
/// that speaks first; one that is spoken to first is reached by
/// [`reaching_endpoint_pair`] instead. Both ends binding it is what they used
/// to do, and an address can be bound once, so whichever started second got
/// `AddrInUse` and no data moved at all.
///
/// A device is neither bound nor connected -- it is opened -- so for one of
/// those this is [`bind_endpoint_pair`] by another name. Two opens of a device
/// are fine where two binds of a socket are not, which is why the device
/// handler was the only one that ever worked.
///
/// # Arguments
///
/// * `what`   - What the endpoint is for, as errors name it.
/// * `config` - The endpoint to open.
///
/// # Returns
///
/// The reader and the writer, the writer a duplicate of the reader.
///
/// # Errors
///
/// As for [`hearing_endpoint_pair`].
pub fn connect_endpoint_pair(
    what: &str,
    config: &EndpointConfig,
) -> TcsResult<(
    Box<dyn EndpointReadable + Send>,
    Box<dyn EndpointWritable + Send>,
)> {
    hearing_endpoint_pair(what, config, None)
}

/// Opens what [`connect_endpoint_pair`] does, for a device whose node may
/// say where it sends from.
///
/// A datagram device that speaks first is learnt from what arrives, so the
/// first sender heard would otherwise be taken for it, whoever that was.
/// Where its node states `sends_from`, its datagrams are read from there and
/// nowhere else, as a device reached at a stated address is read: see
/// [`EndpointReadable::strangers`]. Nothing changes for anything else.
///
/// # Arguments
///
/// * `what`       - What the endpoint is for, as errors name it.
/// * `config`     - The endpoint to open.
/// * `sends_from` - Where a datagram device's datagrams are read from, and
///                  nowhere else; `None` to learn it from the first to
///                  arrive. Ignored for anything but a datagram device.
///
/// # Returns
///
/// The reader and the writer, the writer a duplicate of the reader.
///
/// # Errors
///
/// What opening, restricting or duplicating the endpoint failed with, and
/// `TcsError::Config` for a type this build does not contain.
pub fn hearing_endpoint_pair(
    what: &str,
    config: &EndpointConfig,
    sends_from: Option<&SendsFrom>,
) -> TcsResult<(
    Box<dyn EndpointReadable + Send>,
    Box<dyn EndpointWritable + Send>,
)> {
    match config {
        EndpointConfig::Network(net_config) => match net_config.protocol {
            // Bound, not connected: the device is the end that speaks first
            // over UDP, so this is the end that has to be findable.
            NetworkProtocol::Udp => {
                let mut reader = UdpEndpoint::new(what, net_config)?;
                if let Some(from) = sends_from {
                    reader.hear_only(what, from)?;
                }
                let writer = reader.try_clone()?;
                Ok((Box::new(reader), Box::new(writer)))
            }
            NetworkProtocol::Tcp => {
                let reader = TcpEndpoint::connect_retrying(what, net_config)?;
                let writer = reader.try_clone()?;
                Ok((Box::new(reader), Box::new(writer)))
            }
            // A Unix socket divides as TCP and UDP divide, for the same
            // reason: a stream is accepted and a datagram is not. The
            // difference is only that both are named by a path. Linux
            // alone: a page's sockets are named by address.
            #[cfg(target_os = "linux")]
            NetworkProtocol::UnixStream => {
                let reader =
                    UnixStreamEndpoint::connect_retrying(what, net_config)?;
                let writer = reader.try_clone()?;
                Ok((Box::new(reader), Box::new(writer)))
            }
            #[cfg(not(target_os = "linux"))]
            NetworkProtocol::UnixStream | NetworkProtocol::UnixDgram => {
                Err(TcsError::Config(format!(
                    "{what}: a Unix-domain socket is named by a path, which a \
                     web page's sockets are not: reach the device over udp \
                     or tcp"
                )))
            }
            #[cfg(target_os = "linux")]
            NetworkProtocol::UnixDgram => {
                let mut reader = UnixDatagramEndpoint::bind(what, net_config)?;
                if let Some(from) = sends_from {
                    reader.hear_only(what, from)?;
                }
                let writer = reader.try_clone()?;
                Ok((Box::new(reader), Box::new(writer)))
            }
            // Connected, whichever way the device is used: a raw socket has
            // no port to wait at, and a connected one hears only its device.
            // See node/device/network/raw.
            #[cfg(feature = "raw")]
            NetworkProtocol::Raw(_) => {
                let reader = RawEndpoint::connect(what, net_config)?;
                let writer = reader.try_clone()?;
                Ok((Box::new(reader), Box::new(writer)))
            }
            #[cfg(not(feature = "raw"))]
            NetworkProtocol::Raw(_) => Err(not_built(what, tcsprotocol::RAW)),
        },
        #[cfg(feature = "device-file")]
        EndpointConfig::DeviceFile(dev_config) => {
            let reader = DeviceFileEndpoint::new(what, dev_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // Each of these is a device file with terms of its own, applied when
        // it is opened: see the file for the kind. The duplicate carries what
        // was set rather than setting it again.
        #[cfg(feature = "serial")]
        EndpointConfig::Serial(serial_config) => {
            let reader = SerialEndpoint::new(what, serial_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        #[cfg(feature = "i2c")]
        EndpointConfig::I2c(i2c_config) => {
            let reader = I2cEndpoint::new(what, i2c_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        #[cfg(feature = "spi")]
        EndpointConfig::Spi(spi_config) => {
            let reader = SpiEndpoint::new(what, spi_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A sensor on a thermal mass is opened as the device on its bus is:
        // see node::device::i2c_tmass.
        #[cfg(feature = "i2c_tmass")]
        EndpointConfig::I2cTmass(i2c_config) => {
            let reader = I2cEndpoint::new(what, i2c_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        #[cfg(feature = "spi_tmass")]
        EndpointConfig::SpiTmass(spi_config) => {
            let reader = SpiEndpoint::new(what, spi_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A CAN controller is an interface rather than a file, so this is a
        // socket -- but one socket, shared by the pair, as a device file is:
        // a second socket on the bus would be a second member of it with a
        // filter of its own. Neither bound to an address nor connected to
        // one, so both factories do the same thing with it.
        #[cfg(feature = "can")]
        EndpointConfig::Can(can_config) => {
            let reader = CanEndpoint::new(what, can_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A sensor's buffer: opened and read, and the writer it is paired
        // with has nothing to write. See endpoint_iio.
        #[cfg(feature = "iio")]
        EndpointConfig::Iio(iio_config) => {
            let reader = IioEndpoint::new(what, iio_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A hand controller's axes: opened, checked and read, and the
        // writer it is paired with has nothing to write. See
        // node::device::evdev.
        #[cfg(feature = "evdev")]
        EndpointConfig::Evdev(evdev_config) => {
            let reader = EvdevEndpoint::new(what, evdev_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A PTP hardware clock: opened, its way of being read found and
        // logged, and read; the writer it is paired with has nothing to
        // write. See node::device::phc.
        #[cfg(feature = "phc")]
        EndpointConfig::Phc(phc_config) => {
            let reader = PhcEndpoint::new(what, phc_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A camera: opened, its frame set and its buffers mapped, and the
        // newest frame taken at each read; the writer it is paired with has
        // nothing to write. See node::device::v4l2.
        #[cfg(feature = "v4l2")]
        EndpointConfig::V4l2(v4l2_config) => {
            let reader = V4l2Endpoint::new(what, v4l2_config)?;
            let writer = reader.writer()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A vendor-specific USB device: found by its IDs, its interfaces
        // claimed, and its IN endpoint read; the writer shares the device,
        // and sends through its OUT endpoint. See node::device::usb.
        #[cfg(feature = "usb")]
        EndpointConfig::Usb(usb_config) => {
            let reader = UsbEndpoint::new(what, usb_config)?;
            let writer = reader.writer();
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A channel to another core: a character device carrying whole
        // messages both ways. See endpoint_rpmsg.
        #[cfg(feature = "rpmsg")]
        EndpointConfig::Rpmsg(rpmsg_config) => {
            let reader = RpmsgEndpoint::new(what, rpmsg_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // Discrete lines, watched for changes or driven: the request is made
        // once and the pair shares its descriptor, the kernel giving a line
        // to one request at a time, and what one half is told the other
        // reports -- a report asked for, a value passed on. See node/gpio.
        #[cfg(any(
            feature = "gpio_in",
            feature = "gpio_out",
            feature = "gpio_inout"
        ))]
        EndpointConfig::Gpio(gpio_config) => {
            let reader = GpioEndpoint::new(what, gpio_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A synchronous line, which the kernel drives as a network interface:
        // the line is set up once and the pair shares the socket its frames
        // come and go on. See node/hdlc.
        #[cfg(feature = "hdlc")]
        EndpointConfig::Hdlc(hdlc_config) => {
            let reader = HdlcEndpoint::new(what, hdlc_config)?;
            let writer = reader.try_clone()?;
            Ok((Box::new(reader), Box::new(writer)))
        }
        // A type this build does not contain. A configuration with one is
        // refused as it is loaded, so this is reached only by an open nothing
        // checked first; it says what the load would have. Unreachable in a
        // build with every type, which is what the allow is for.
        #[allow(unreachable_patterns)]
        other => Err(not_built(what, other.kind().spelling())),
    }
}

/// A reader whose datagrams are CCSDS telecommands under one APID: each
/// header is checked and taken off, and what is under it is what is read.
///
/// For the uplink of a gateway whose packets are CCSDS Space Packets: see
/// [`tcsprotocol::ccsds`]. A datagram whose header is not one -- not a
/// telecommand, another APID, a length it does not say -- is passed over and
/// counted with the strangers, as a datagram from the wrong sender is:
/// nothing in it is acted on, and a flood of them is a count rather than a
/// line in the log apiece. A few at a time, as strangers are, so that a
/// flood costs a read a bounded amount of work.
pub struct CcsdsReader {
    /// What the datagrams are read from.
    inner: Box<dyn EndpointReadable + Send>,
    /// The APID they must carry.
    apid: u16,
    /// Datagrams passed over since [`EndpointReadable::strangers`] last
    /// asked.
    refused: u64,
}

impl CcsdsReader {
    /// Reads telecommands under `apid` from `inner`.
    ///
    /// # Arguments
    ///
    /// * `inner` - What the datagrams are read from.
    /// * `apid`  - The APID they must carry.
    ///
    /// # Returns
    ///
    /// The reader, with nothing passed over yet.
    pub fn of(inner: Box<dyn EndpointReadable + Send>, apid: u16) -> Self {
        CcsdsReader {
            inner,
            apid,
            refused: 0,
        }
    }
}

impl EndpointWaitable for CcsdsReader {
    fn io_source(&self) -> Source {
        self.inner.io_source()
    }

    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        self.inner.wait_for_event(cmd, timeout_ms)
    }
}

impl EndpointReadable for CcsdsReader {
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize> {
        for _ in 0..STRANGERS_PER_READ {
            let got = self.inner.read(buffer)?;
            if got == 0 {
                return Ok(0);
            }
            match tcsprotocol::ccsds::read_header(
                &buffer[..got],
                tcsprotocol::ccsds::PacketType::Telecommand,
                self.apid,
            ) {
                Ok(data) => {
                    // Moved down over the header rather than copied out, so
                    // that reading allocates nothing.
                    let size = data.len();
                    buffer
                        .copy_within(tcsprotocol::ccsds::HEADER_BYTES..got, 0);
                    return Ok(size);
                }
                Err(_) => self.refused += 1,
            }
        }
        Ok(0)
    }

    fn strangers(&mut self) -> u64 {
        self.inner.strangers() + std::mem::take(&mut self.refused)
    }

    fn due(&self) -> bool {
        self.inner.due()
    }

    fn due_at(&self) -> Option<Instant> {
        self.inner.due_at()
    }
}

/// A writer whose every datagram is a CCSDS telemetry packet under one
/// APID: a header goes on each, counted by the writer's own sequence count.
///
/// For a source's downlink through a gateway whose packets are CCSDS Space
/// Packets: see [`tcsprotocol::ccsds`]. The packet is made in room the
/// writer keeps, which grows to the largest datum and no further, so that
/// writing allocates nothing once that has been seen.
pub struct CcsdsWriter {
    /// What the packets are written to.
    inner: Box<dyn EndpointWritable + Send>,
    /// The APID, the type and the count.
    sender: tcsprotocol::ccsds::Sender,
    /// Where each packet is made.
    room: Vec<u8>,
}

impl CcsdsWriter {
    /// Writes telemetry under `apid` to `inner`.
    ///
    /// # Arguments
    ///
    /// * `inner` - What the packets are written to.
    /// * `apid`  - The APID they carry.
    ///
    /// # Returns
    ///
    /// The writer, its count at nought.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` for an APID past eleven bits.
    pub fn of(
        inner: Box<dyn EndpointWritable + Send>,
        apid: u16,
    ) -> TcsResult<Self> {
        let sender = tcsprotocol::ccsds::Sender::new(
            tcsprotocol::ccsds::PacketType::Telemetry,
            apid,
        )
        .map_err(|fault| TcsError::Config(fault.to_string()))?;
        Ok(CcsdsWriter {
            inner,
            sender,
            room: Vec::new(),
        })
    }
}

impl EndpointWaitable for CcsdsWriter {
    fn io_source(&self) -> Source {
        self.inner.io_source()
    }

    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        self.inner.wait_for_event(cmd, timeout_ms)
    }
}

impl EndpointWritable for CcsdsWriter {
    /// Writes `data` as one packet, and says how much of `data` went: all of
    /// it, none, or what went after the header of a packet only partly
    /// written.
    fn write(&mut self, data: &[u8]) -> TcsResult<usize> {
        let total = tcsprotocol::ccsds::HEADER_BYTES + data.len();
        if self.room.len() < total {
            self.room.resize(total, 0);
        }
        let packet = self
            .sender
            .frame(&mut self.room, data)
            .map_err(|fault| TcsError::Endpoint(fault.to_string()))?;
        let wrote = self.inner.write(packet)?;
        Ok(match wrote == packet.len() {
            true => data.len(),
            false => wrote.saturating_sub(tcsprotocol::ccsds::HEADER_BYTES),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A framed writer's packets read back through a framed reader, under
    /// the one APID, and nothing else is read: an unframed datagram, one
    /// under another APID and telemetry where a telecommand belongs are
    /// each passed over and counted.
    #[test]
    fn framed_datagrams_round_trip_and_the_rest_are_counted() {
        use tcsos::net::UdpSocket;
        let at = NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: "127.0.0.1".to_string(),
            port: 0,
        };
        let inner = UdpEndpoint::new("uplink", &at).expect("bound");
        let here = inner.local_addr().expect("where it is bound");
        let mut reader = CcsdsReader::of(Box::new(inner), 0x123);

        let ground = UdpSocket::bind("127.0.0.1:0").expect("a ground");
        let mut sender = tcsprotocol::ccsds::Sender::new(
            tcsprotocol::ccsds::PacketType::Telecommand,
            0x123,
        )
        .expect("an APID");
        let mut room = [0u8; 64];
        let mut wrong = tcsprotocol::ccsds::Sender::new(
            tcsprotocol::ccsds::PacketType::Telecommand,
            0x124,
        )
        .expect("an APID");
        let mut telemetry = tcsprotocol::ccsds::Sender::new(
            tcsprotocol::ccsds::PacketType::Telemetry,
            0x123,
        )
        .expect("an APID");
        ground.send_to(b"unframed", here).expect("sent");
        let packet = wrong.frame(&mut room, b"wrong").expect("framed");
        ground.send_to(packet, here).expect("sent");
        let packet = telemetry.frame(&mut room, b"tm").expect("framed");
        ground.send_to(packet, here).expect("sent");
        let packet = sender.frame(&mut room, b"set 21").expect("framed");
        ground.send_to(packet, here).expect("sent");

        // Each datagram passed over is a read that gives nothing.
        let mut buffer = [0u8; 64];
        let got = tcs_testing::read_soon(
            &[reader.io_source()],
            tcsos::time::Duration::from_secs(1),
            "the framed telecommand",
            || {
                let got = reader.read(&mut buffer).expect("a read");
                (got > 0).then_some(got)
            },
        );
        assert_eq!(&buffer[..got], b"set 21");
        assert_eq!(reader.strangers(), 3, "three passed over");
        assert_eq!(reader.strangers(), 0, "and counted once");

        // The other way: telemetry under the downlink's APID.
        let to = ground.local_addr().expect("where the ground is");
        let ground_at = NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: to.ip().to_string(),
            port: to.port(),
        };
        let (_, inner) =
            bind_oc_pair("downlink", &at, Some(&ground_at)).expect("bound");
        let mut writer = CcsdsWriter::of(inner, 0x201).expect("an APID");
        assert_eq!(writer.write(&[1, 2, 3]).expect("written"), 3);
        assert_eq!(writer.write(&[4]).expect("written"), 1);
        assert!(writer.write(&[]).is_err(), "an empty packet is refused");
        ground
            .set_read_timeout(Some(tcsos::time::Duration::from_secs(5)))
            .expect("a timeout");
        let mut arrived = [0u8; 64];
        let (size, _) = ground.recv_from(&mut arrived).expect("a packet");
        assert_eq!(
            &arrived[..size],
            [0x02, 0x01, 0xC0, 0x00, 0x00, 0x02, 1, 2, 3]
        );
        let (size, _) = ground.recv_from(&mut arrived).expect("a packet");
        assert_eq!(&arrived[..size], [0x02, 0x01, 0xC0, 0x01, 0x00, 0x00, 4]);
    }

    #[test]
    fn test_wait_result() {
        assert_eq!(WaitResult::IoReady, WaitResult::IoReady);
        assert_ne!(WaitResult::IoReady, WaitResult::Timeout);
    }
}
