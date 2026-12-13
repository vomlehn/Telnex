//! The UDP endpoint: one datagram socket, read and written by two conduits.
//!
//! Used for both sides of a handler. The OC side binds the address the ground
//! was told to send to; the device side binds the address its device sends
//! to, since a datagram device is the end that speaks first. Either way the
//! far end is learnt rather than configured -- a datagram's sender is the only
//! statement of where it came from -- which is why a write before anything has
//! been read is an error rather than a write of no bytes.
//!
//! See [`crate::endpoint`] for the traits, and
//! [`crate::endpoint::connect_endpoint_pair`] for which end binds what.

use std::io;
use std::sync::{Arc, Mutex};
use tcsos::net::{SocketAddr, UdpSocket};
use tcsos::wait::{Ready, Source, Waitable};

use tcsprotocol::{NetworkConfig, SendsFrom, TcsError, TcsResult};

use crate::endpoint::bind_failed;
use crate::endpoint::{
    wait_for_fds, EndpointReadable, EndpointWaitable, EndpointWritable,
    WaitResult, STRANGERS_PER_READ,
};

/// UDP endpoint for network communication
pub struct UdpEndpoint {
    /// The handler this endpoint belongs to, as the device configuration
    /// names it, so that what this endpoint says of itself says which handler
    /// it is for.
    what: String,
    socket: UdpSocket,
    /// Where the other end of this link last spoke from.
    ///
    /// Learnt from what arrives, which is how the command interpreter answers
    /// the ground: `recv_from` then `send_to`. It is what a device's own
    /// socket has to go on -- the device is the end that speaks first over
    /// UDP and no configuration says where it will speak from.
    ///
    /// Shared with every duplicate of this endpoint, so that the conduit
    /// reading the socket teaches the conduit writing it where to send.
    peer: Arc<Mutex<Option<SocketAddr>>>,
    /// Or where the configuration says the other end is, for a link that is
    /// written down at both ends.
    ///
    /// A device's ground link is: `device_telemetry.dest_base` counted on by
    /// the device's id, which is what the MOC binds. Stated beats learnt, so
    /// this sends there from the first datagram -- a ground station does not
    /// have to say hello to be sent to, and one that said hello once and was
    /// then cut off by a START_DH rebinding this socket is a failure mode
    /// that has gone with it.
    told: Option<SocketAddr>,
    /// The one sender whose datagrams are read, for a device that is
    /// reached where its node says it is, or that speaks first from where
    /// its node says.
    ///
    /// Everything else that arrives is a stranger's: turned away and
    /// counted, rather than handed on as a reading from the device. Only
    /// where the far end is known before it speaks -- see
    /// [`UdpEndpoint::reaching`] and [`UdpEndpoint::hear_only`]; a device
    /// that speaks first and says nothing of where from is learnt from what
    /// arrives.
    only_from: Option<SocketAddr>,
    /// Datagrams turned away since [`EndpointReadable::strangers`] last asked.
    strangers: u64,
}

impl UdpEndpoint {
    pub fn new(what: &str, config: &NetworkConfig) -> TcsResult<Self> {
        Self::bound(what, config, None)
    }

    /// Makes an endpoint for a device that is spoken to first: a heater, a
    /// valve, or a sensor that is asked.
    ///
    /// Such a device says nothing until it is spoken to, so there is nothing
    /// to learn from it first, and the arrangement for a device that speaks
    /// first cannot work: this end would bind the configured address and wait
    /// to be told where its device is by a device waiting to be told
    /// something. It would wait for ever, and every write would be refused for
    /// want of a peer -- a heater the vehicle decided to switch on and could
    /// not reach, a trigger with nowhere to go.
    ///
    /// So the two ends swap roles. What the node says is where the vehicle
    /// reaches the device, which is what the attribute means everywhere else:
    /// the device waits there and this sends to it. The local port is
    /// whatever is free, because nothing has to find this end before it has
    /// spoken, and an answer comes back to it.
    ///
    /// # Arguments
    ///
    /// * `what`   - The handler's name, for what the endpoint says of
    ///              itself.
    /// * `config` - The node's network configuration: where the device
    ///              waits, an IP address (not a host name) and a port.
    ///
    /// # Returns
    ///
    /// The endpoint, bound to any free port of the device's family, sending
    /// to the device and reading only what comes from it.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` if the configured address is not an IP address
    /// and port, or the socket cannot be bound; `TcsError::Io` if it cannot
    /// be made non-blocking.
    pub fn reaching(what: &str, config: &NetworkConfig) -> TcsResult<Self> {
        let told = format!("{}:{}", config.address, config.port)
            .parse::<SocketAddr>()
            .map_err(|e| {
                TcsError::Config(format!(
                    "{what}: \"{}:{}\" is where the configuration says the \
                     device is, and it is not an address: {e}",
                    config.address, config.port
                ))
            })?;
        // Any interface, any free port. The family follows the device's, so
        // that a socket bound here can reach it at all.
        let mine = NetworkConfig {
            protocol: config.protocol,
            address: if told.is_ipv6() { "::" } else { "0.0.0.0" }.to_string(),
            port: 0,
        };
        let mut reaching = Self::bound(what, &mine, Some(told))?;
        reaching.only_from = Some(told);
        Ok(reaching)
    }

    /// Makes an endpoint that sends where the configuration says, not where
    /// it was last spoken to from.
    ///
    /// For a link whose far end is written down: a device's ground link, both
    /// ends of which come out of `device_telemetry`. `dest` is that far end.
    ///
    /// # Arguments
    ///
    /// * `what`   - The handler's name, for what the endpoint says of
    ///              itself.
    /// * `config` - The address and port this end binds.
    /// * `dest`   - The far end, which every write goes to: an IP address
    ///              (not a host name) and a port.
    ///
    /// # Returns
    ///
    /// The endpoint, bound and told where to send.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` if `dest` is not an IP address and port, or the
    /// socket cannot be bound; `TcsError::Io` if it cannot be made
    /// non-blocking.
    pub fn sending_to(
        what: &str,
        config: &NetworkConfig,
        dest: &NetworkConfig,
    ) -> TcsResult<Self> {
        let told = format!("{}:{}", dest.address, dest.port)
            .parse::<SocketAddr>()
            .map_err(|e| {
                TcsError::Config(format!(
                    "{what}: \"{}:{}\" is where the configuration says the \
                     ground is, and it is not an address: {e}",
                    dest.address, dest.port
                ))
            })?;
        Self::bound(what, config, Some(told))
    }

    /// Binds a non-blocking socket to the configured address and makes the
    /// endpoint on it, with no peer learnt yet and nobody turned away.
    ///
    /// # Arguments
    ///
    /// * `what`   - The handler's name, for what the endpoint says of
    ///              itself.
    /// * `config` - The address and port to bind.
    /// * `told`   - Where every write goes, if the configuration says;
    ///              `None` to send to wherever the far end last spoke from.
    ///
    /// # Returns
    ///
    /// The endpoint.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` if the address cannot be bound, saying so plainly
    /// when something else holds it; `TcsError::Io` if the socket cannot be
    /// made non-blocking.
    fn bound(
        what: &str,
        config: &NetworkConfig,
        told: Option<SocketAddr>,
    ) -> TcsResult<Self> {
        let addr = format!("{}:{}", config.address, config.port);
        let socket = UdpSocket::bind(&addr).map_err(|e| {
            bind_failed(&format!("{what} UDP endpoint"), &addr, e)
        })?;
        socket.set_nonblocking(true)?;

        Ok(Self {
            what: what.to_string(),
            socket,
            peer: Arc::new(Mutex::new(None)),
            told,
            only_from: None,
            strangers: 0,
        })
    }

    pub fn connect(&self, addr: &str) -> TcsResult<()> {
        self.socket.connect(addr)?;
        Ok(())
    }

    /// Reads datagrams from this sender and turns every other away, for a
    /// device that speaks first and whose node says where from.
    ///
    /// # Arguments
    ///
    /// * `what` - The handler's name, for the error.
    /// * `from` - Where the device sends from, which must be a socket
    ///            address.
    ///
    /// # Errors
    ///
    /// `TcsError::Config` if `from` is a path, which no UDP device sends
    /// from.
    pub fn hear_only(&mut self, what: &str, from: &SendsFrom) -> TcsResult<()> {
        match from {
            SendsFrom::Socket(at) => {
                self.only_from = Some(*at);
                Ok(())
            }
            SendsFrom::Path(path) => Err(TcsError::Config(format!(
                "{what}: sends_from {path:?} is a path, and this is a UDP \
                 socket, whose device sends from a host and a port"
            ))),
        }
    }

    /// Makes a second endpoint on the same socket.
    ///
    /// An address can be bound once, so a conduit pair reading and writing one
    /// endpoint shares the socket rather than binding it twice.
    ///
    /// # Returns
    ///
    /// The new endpoint, sharing this one's socket and learnt peer, with its
    /// own count of strangers, starting at none.
    ///
    /// # Errors
    ///
    /// `TcsError::Io` if the socket cannot be duplicated.
    pub fn try_clone(&self) -> TcsResult<Self> {
        Ok(Self {
            what: self.what.clone(),
            socket: self.socket.try_clone()?,
            // Shared, not copied: the point of the duplicate is that one
            // conduit reads this socket while another writes it, and only the
            // reader learns where the far end is.
            peer: self.peer.clone(),
            told: self.told,
            only_from: self.only_from,
            // Counted where they are read, which is one of the pair.
            strangers: 0,
        })
    }

    /// Where this end is bound.
    ///
    /// # Returns
    ///
    /// The address, or `None` where the system cannot say.
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.socket.local_addr().ok()
    }

    /// Where the far end last spoke from, if it has.
    pub fn peer(&self) -> Option<SocketAddr> {
        self.peer.lock().ok().and_then(|guard| *guard)
    }
}

impl EndpointWaitable for UdpEndpoint {
    fn io_source(&self) -> Source {
        self.socket.source()
    }

    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointReadable for UdpEndpoint {
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize> {
        // recv_from rather than recv, so that answering is possible: a
        // datagram's sender is the only statement of where the far end is.
        //
        // A stranger's datagram is passed over and the next one looked at,
        // a few at a time: a flood of them costs this read a bounded amount
        // of work rather than the pass, and what is left is looked at on the
        // next.
        //
        // Its whole length is asked for, not what fitted: a datagram longer
        // than the buffer, which the configuration sized by the most this
        // node takes, would otherwise be cut short without a word and
        // passed on as though it were whole.
        for _ in 0..STRANGERS_PER_READ {
            match tcsos::net::receive_from_whole_length(&self.socket, buffer) {
                Ok((_, from))
                    if self.only_from.is_some_and(|only| from != only) =>
                {
                    self.strangers += 1;
                }
                Ok((n, from)) => {
                    if let Ok(mut peer) = self.peer.lock() {
                        *peer = Some(from);
                    }
                    if n > buffer.len() {
                        return Err(TcsError::Endpoint(format!(
                            "{}: a datagram of {n} bytes from {from} is \
                             longer than the {} the configuration says it \
                             carries, and is refused rather than cut short: \
                             send less, or state a larger type",
                            self.what,
                            buffer.len()
                        )));
                    }
                    return Ok(n);
                }
                Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(0)
                }
                Err(e) => return Err(TcsError::Io(e)),
            }
        }
        Ok(0)
    }

    fn strangers(&mut self) -> u64 {
        std::mem::take(&mut self.strangers)
    }
}

impl EndpointWritable for UdpEndpoint {
    fn write(&mut self, data: &[u8]) -> TcsResult<usize> {
        // Where the configuration says, or where the far end last spoke
        // from. Nowhere to send until one of the two is known: reported
        // rather than counted as a write of no bytes, because the data is
        // dropped and a write that moved nothing is not a write that
        // succeeded.
        let peer = self.told.or_else(|| self.peer()).ok_or_else(|| {
            TcsError::Endpoint(format!(
                "{}: nothing says where the far end is -- the configuration \
                 states none and nothing has been received on this socket yet",
                self.what
            ))
        })?;

        match self.socket.send_to(data, peer) {
            Ok(n) => Ok(n),
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => Ok(0),
            Err(e) => Err(TcsError::Io(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A datagram longer than the buffer it is read into is refused, not
    /// cut short and passed on, and the next is read whole.
    #[test]
    fn a_datagram_longer_than_its_buffer_is_refused() {
        use tcsprotocol::NetworkProtocol;

        let config = NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: "127.0.0.1".to_string(),
            port: 0,
        };
        let mut endpoint = UdpEndpoint::new("sensor", &config).expect("bound");
        let at = endpoint.local_addr().expect("bound");
        let sender = UdpSocket::bind("127.0.0.1:0").expect("a sender");
        sender.send_to(&[1; 9], at).expect("sent");
        sender.send_to(&[2; 8], at).expect("sent");

        let mut buffer = [0u8; 8];
        // Over the loopback a datagram is waiting once send_to returns.
        let why = endpoint.read(&mut buffer).expect_err("refused").to_string();
        assert!(why.contains("9 bytes") && why.contains("8"), "{why}");
        assert_eq!(endpoint.read(&mut buffer).expect("read"), 8);
        assert_eq!(buffer, [2; 8]);
    }

    /// An endpoint told where the far end is sends there, unprompted.
    ///
    /// Which is what a device's ground link is: both ends are written in the
    /// configuration, so the first datagram of telemetry goes to the ground
    /// without the ground having said anything. It used to have to say hello
    /// once a second, because this socket is rebound by every START_DH and
    /// the peer it had learnt went with it.
    #[test]
    fn an_endpoint_told_where_the_ground_is_sends_there() {
        use tcsos::net::UdpSocket;
        use tcsos::time::Duration;
        use tcsprotocol::NetworkProtocol;

        // The ground's end, bound and listening, and the vehicle's, which is
        // a port the system chooses.
        let ground = UdpSocket::bind("127.0.0.1:0").unwrap();
        ground
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let at = ground.local_addr().unwrap();

        let mine = NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: "127.0.0.1".to_string(),
            port: 0,
        };
        let theirs = NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: at.ip().to_string(),
            port: at.port(),
        };

        let reader =
            UdpEndpoint::sending_to("auto-send", &mine, &theirs).unwrap();
        let mut writer = reader.try_clone().unwrap();

        // Nothing has arrived on it, and it sends all the same.
        assert_eq!(
            writer.write(b"telemetry").expect("it knows where to send"),
            b"telemetry".len()
        );

        let mut buffer = [0u8; 64];
        let (size, _) = ground
            .recv_from(&mut buffer)
            .expect("the ground should be sent to without asking");
        assert_eq!(&buffer[..size], b"telemetry");

        // And what the configuration says beats what arrives: a datagram from
        // somewhere else does not move the link.
        let stranger = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut reading = reader;
        stranger
            .send_to(b"from the ground", mine_address(&writer))
            .expect("it is sent");
        let mut into = [0u8; 64];
        // Read so that the peer is learnt, which is what would have taken the
        // link over before.
        let _ = reading.read(&mut into);
        writer
            .write(b"again")
            .expect("it still knows where to send");
        let (size, _) = ground
            .recv_from(&mut buffer)
            .expect("the stranger should not have taken the link");
        assert_eq!(&buffer[..size], b"again");
    }

    /// An actuator is sent to where the node says it is.
    ///
    /// The case the ordinary arrangement cannot serve. A heater never speaks,
    /// so an endpoint that bound its address and waited to learn where it was
    /// would wait for ever and refuse every write for want of a peer -- the
    /// vehicle deciding to switch the heaters on and having nowhere to send
    /// it. Here the actuator is the end that waits and the vehicle sends to the
    /// configured address, which is what that address means.
    #[test]
    fn a_driven_device_is_sent_to_where_the_node_says_it_is() {
        use tcsos::net::UdpSocket;
        use tcsos::time::Duration;
        use tcsprotocol::NetworkProtocol;

        // The heater, waiting where the configuration says it is.
        let heater = UdpSocket::bind("127.0.0.1:0").unwrap();
        heater
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let at = heater.local_addr().unwrap();

        let device = NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: at.ip().to_string(),
            port: at.port(),
        };

        let reader = UdpEndpoint::reaching("heaters_1", &device).unwrap();
        let mut writer = reader.try_clone().unwrap();

        // Not bound to the device's address: that is the device's, and two
        // binds of one address is what the old arrangement would have come
        // to here.
        assert_ne!(
            mine_address(&writer),
            at,
            "the vehicle bound the address its device is waiting at"
        );

        // The heater has said nothing, and the decision reaches it anyway.
        assert_eq!(writer.write(b"1").expect("it knows where to send"), 1);
        let mut buffer = [0u8; 8];
        let (size, from) = heater
            .recv_from(&mut buffer)
            .expect("a heater should be driven without asking to be");
        assert_eq!(&buffer[..size], b"1");
        // By port: this end is bound to any interface, so where it says it is
        // and where a datagram from it appears to come from differ in the
        // address and agree in the port.
        assert_eq!(from.port(), mine_address(&writer).port());

        // And what the node says goes on beating what arrives: a stranger
        // that speaks to this end does not become the heater.
        let stranger = UdpSocket::bind("127.0.0.1:0").unwrap();
        stranger
            .send_to(b"hello", ("127.0.0.1", mine_address(&writer).port()))
            .unwrap();
        let mut reading = reader;
        let mut into = [0u8; 64];
        let _ = reading.read(&mut into);
        writer.write(b"0").expect("it still knows where to send");
        let (size, _) = heater
            .recv_from(&mut buffer)
            .expect("the stranger should not have taken the link");
        assert_eq!(&buffer[..size], b"0");
    }

    /// A device that is asked is sent its trigger where the node says it
    /// is, before it has said anything, and its answer comes back.
    ///
    /// The arrangement for a device that speaks first would bind that
    /// address and wait, and the trigger would have nowhere to go until the
    /// device, waiting to be asked, had spoken -- which it never would.
    #[test]
    fn an_asked_device_is_sent_its_trigger_where_the_node_says_it_is() {
        use tcsos::net::UdpSocket;
        use tcsos::time::{Duration, Instant};
        use tcsprotocol::NetworkProtocol;

        // The sensor, waiting to be asked where the configuration says.
        let sensor = UdpSocket::bind("127.0.0.1:0").unwrap();
        sensor
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let at = sensor.local_addr().unwrap();
        let device = NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: at.ip().to_string(),
            port: at.port(),
        };

        let mut reader = UdpEndpoint::reaching("temp_1", &device).unwrap();
        let mut writer = reader.try_clone().unwrap();

        assert_eq!(writer.write(b"READ\r").expect("somewhere to send"), 5);
        let mut asked = [0u8; 8];
        let (size, from) = sensor
            .recv_from(&mut asked)
            .expect("the trigger should reach the sensor unprompted");
        assert_eq!(&asked[..size], b"READ\r");

        sensor.send_to(b"21.5", from).expect("the answer goes");
        let mut into = [0u8; 64];
        let deadline = Instant::now() + Duration::from_secs(2);
        let size = loop {
            match reader.read(&mut into).expect("a read") {
                0 if Instant::now() < deadline => tcsos::thread::yield_now(),
                size => break size,
            }
        };
        assert_eq!(&into[..size], b"21.5");
    }

    /// A device reached where it is reads only what comes from there.
    ///
    /// Anything else that can reach the vehicle's port would otherwise be
    /// handed on as the device's reading -- a temperature nobody measured,
    /// voted on and acted on as though it were real. Turned away and
    /// counted, and the device's own datagram behind it still read.
    #[test]
    fn a_stranger_is_turned_away_and_counted() {
        use tcsos::net::UdpSocket;
        use tcsprotocol::NetworkProtocol;

        let sensor = UdpSocket::bind("127.0.0.1:0").unwrap();
        let at = sensor.local_addr().unwrap();
        let device = NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: at.ip().to_string(),
            port: at.port(),
        };
        let mut reader = UdpEndpoint::reaching("temp_1", &device).unwrap();
        let mine = ("127.0.0.1", mine_address(&reader).port());

        let stranger = UdpSocket::bind("127.0.0.1:0").unwrap();
        stranger.send_to(b"99.9", mine).unwrap();
        stranger.send_to(b"99.9", mine).unwrap();
        sensor.send_to(b"21.5", mine).unwrap();

        let mut into = [0u8; 64];
        let size = read_soon(&mut reader, &mut into);
        assert_eq!(
            &into[..size],
            b"21.5",
            "the stranger's was read as the device's"
        );
        assert_eq!(reader.strangers(), 2);
        assert_eq!(reader.strangers(), 0, "counted once, and asked once");
    }

    /// Reads what arrives within two seconds: a datagram sent over the
    /// loopback is readable at once, nearly always, and the test is not about
    /// when.
    ///
    /// # Arguments
    ///
    /// * `reader` - The endpoint to read.
    /// * `into`   - Where the datagram is put.
    ///
    /// # Returns
    ///
    /// The datagram's length, or 0 if nothing arrived in time.
    ///
    /// # Panics
    ///
    /// If a read fails.
    fn read_soon(reader: &mut UdpEndpoint, into: &mut [u8]) -> usize {
        let deadline =
            tcsos::time::Instant::now() + tcsos::time::Duration::from_secs(2);
        loop {
            match reader.read(into).expect("a read") {
                0 if tcsos::time::Instant::now() < deadline => {
                    tcsos::thread::yield_now()
                }
                size => return size,
            }
        }
    }

    /// Where an endpoint's own socket is bound, for a test that has to send
    /// to it.
    fn mine_address(endpoint: &UdpEndpoint) -> tcsos::net::SocketAddr {
        endpoint.socket.local_addr().expect("where it is bound")
    }

    /// A handler's OC socket cannot send until the ground has spoken, and can
    /// afterwards.
    ///
    /// The writing conduit holds a duplicate of the socket the reading conduit
    /// holds, so this also checks that the address one learns is the address
    /// the other sends to.
    #[test]
    fn a_udp_endpoint_learns_where_to_answer() {
        use tcsos::net::UdpSocket;
        use tcsprotocol::NetworkProtocol;

        // Port 0, bound by the endpoint itself, so the test takes whatever is
        // free and cannot collide with another test or a running tcspecial.
        // The port is read back from the endpoint's own socket. It used to be
        // found by binding a socket of the test's, reading its port and
        // dropping it, and then bound again here -- and between the drop and
        // the bind another test could take it.
        let config = NetworkConfig {
            protocol: NetworkProtocol::Udp,
            address: "127.0.0.1".to_string(),
            port: 0,
        };

        let mut reader = UdpEndpoint::new("beacon", &config).unwrap();
        let addr = reader.socket.local_addr().unwrap();
        let mut writer = reader.try_clone().unwrap();

        // Nothing has arrived, so there is nowhere to answer.
        assert!(
            writer.write(b"telemetry").is_err(),
            "sending with no known peer should be reported, not silently \
             dropped"
        );

        let ground = UdpSocket::bind("127.0.0.1:0").unwrap();
        let ground_addr = ground.local_addr().unwrap();
        ground.send_to(b"command", addr).unwrap();

        // The socket is non-blocking, so a read may find nothing yet.
        let mut buffer = [0u8; 64];
        let got = tcs_testing::read_soon(
            &[reader.io_source()],
            tcsos::time::Duration::from_secs(1),
            "the command",
            || {
                let got = reader.read(&mut buffer).unwrap();
                (got > 0).then_some(got)
            },
        );
        assert_eq!(&buffer[..got], b"command");
        assert_eq!(reader.peer(), Some(ground_addr));
        // The duplicate learnt it too, which is the point of sharing.
        assert_eq!(writer.peer(), Some(ground_addr));

        let sent = writer.write(b"telemetry").unwrap();
        assert_eq!(sent, b"telemetry".len());

        ground
            .set_read_timeout(Some(tcsos::time::Duration::from_secs(2)))
            .unwrap();
        let (n, from) = ground.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..n], b"telemetry");
        assert_eq!(
            from, addr,
            "the answer came from the address the ground sent to"
        );
    }
}
