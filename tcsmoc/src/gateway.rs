//! Getting the vehicle's data from a gateway node, on the ground.
//!
//! A gateway node is the ground's end of the vehicle's data. tcspecial sends
//! what each node drawn into it produces as UDP datagrams to the node's
//! `ground_base` address, at its port plus the source node's node id -- see
//! `tcsprotocol::graph::telemetry`, which is where both ends work that out.
//! So a gateway node is a set of ports, one per source, and the port a datagram
//! arrives at says which node sent it.
//!
//! Ground software does not open those ports itself. It names the gateway node
//! in the configuration, [`GatewayReceiver::open`]s it, and calls
//! [`GatewayReceiver::receive`] for each datum, which comes back with the name
//! of the node that produced it: what to do with it next -- process it, display
//! it, log it -- is the caller's. One function between the configuration and
//! the data means one place that counts ports, and it is the same counting the
//! vehicle does.
//!
//! A consolidator's datum is a structure of its inputs, and is handed out
//! whole, named by the consolidator, as any node's datum is: the
//! configuration's own XTCE describes it, and
//! `tcsprotocol::consolidation::Layout::unpack` takes it apart for a
//! station that wants each input's value. A receive checks it against the
//! layout the configuration gives, the one the vehicle packed by, and
//! refuses one that layout cannot have made.

use std::path::Path;
use tcsos::net::UdpSocket;
use tcsos::time::{Duration, Instant};
use tcsos::wait::{Ready, Waitable, Watch};

use tcsprotocol::ccsds::{self, PacketType};
use tcsprotocol::consolidation::Layout;
use tcsprotocol::graph::telemetry::{self, Telemetered, Via};
use tcsprotocol::graph::Graph;
use tcsprotocol::link_type::{uncounted, Count};

use crate::matched::Matched;

/// What the ground's end of the `device_telemetry` links is called.
pub const DEVICE_TELEMETRY: &str = "device_telemetry";

/// Room for any datagram there is: the size of a buffer that
/// [`GatewayReceiver::receive_into`] can always fill, whatever node it is.
/// A buffer for one node is better made [`GatewayReceiver::datum_bytes`],
/// the largest its sources can send.
pub const DATUM_BYTES: usize = 65_536;

/// One datum from the vehicle, and the node that produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// The node drawn into the gateway node that produced this.
    pub source: String,
    /// What it produced, exactly as it was sent, without the count a string
    /// or bytes is sent the ground after.
    pub data: Vec<u8>,
}

/// Where [`GatewayReceiver::receive_into`] put a datum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arrival {
    /// Which source sent it, as its place in [`GatewayReceiver::sources`]: see
    /// [`GatewayReceiver::source`].
    pub source: usize,
    /// How many bytes of the buffer it filled.
    pub length: usize,
}

/// A gateway node, open on the ground: a port for each node drawn into it.
#[derive(Debug)]
pub struct GatewayReceiver {
    name: String,
    /// Each source and the socket its data arrives at, in the order the
    /// configuration draws them.
    ports: Vec<(String, UdpSocket)>,
    /// How each source's datum is counted, in the same order: `None` for
    /// one of a type with a width of its own, which is sent with no count.
    counts: Vec<Option<Count>>,
    /// The APID each source's packets carry, in the same order, where they
    /// are CCSDS Space Packets, as they are through a `gateway_yamcs` node:
    /// the header is checked and taken off before the count is read.
    apids: Vec<Option<u16>>,
    /// How each source's datum is laid out, in the same order, where it is
    /// a consolidator, and `None` where it is not: what a datum of it is
    /// checked by.
    layouts: Vec<Option<Layout>>,
    /// What a receive waits on, one for each port and in the same order:
    /// made once, when the node is opened.
    fds: Vec<Watch>,
    /// Which port the next receive looks at first, so that one busy source
    /// cannot keep the others waiting.
    next: usize,
    /// Whether the station is matched with the vehicle, where it watches
    /// the beacons: see [`GatewayReceiver::gated_by`]. `None` reads everything.
    gate: Option<Matched>,
    /// The largest datagram any of its sources can send: the largest datum
    /// each can produce, as the configuration says, and the count before it
    /// where it is counted. The vehicle sizes its buffers by the same
    /// figures (`tcsprotocol::graph::largest`).
    datum_bytes: usize,
}

impl GatewayReceiver {
    /// Opens a gateway node of the configuration in a file, as
    /// [`GatewayReceiver::open`] does.
    ///
    /// # Arguments
    ///
    /// * `path`    - The configuration file.
    /// * `gateway` - The gateway node's name.
    ///
    /// # Returns
    ///
    /// The open node.
    ///
    /// # Errors
    ///
    /// A message naming the file where it cannot be loaded, and whatever
    /// [`GatewayReceiver::open`] refuses.
    pub fn open_file(
        path: impl AsRef<Path>,
        gateway: &str,
    ) -> Result<GatewayReceiver, String> {
        let path = path.as_ref();
        let graph = Graph::load(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        GatewayReceiver::open(&graph, gateway)
    }

    /// Opens a gateway node: binds the port each source's data arrives at.
    ///
    /// # Arguments
    ///
    /// * `graph`   - The configuration's graph.
    /// * `gateway` - The gateway node's name.
    ///
    /// # Returns
    ///
    /// The open node, with a hold of its own.
    ///
    /// # Errors
    ///
    /// Refused for a name that is not a gateway node, for one nothing is drawn
    /// into -- it would receive nothing, and a caller waiting on it would wait
    /// for ever -- and for a port that cannot be bound, which says which.
    pub fn open(
        graph: &Graph,
        gateway: &str,
    ) -> Result<GatewayReceiver, String> {
        match graph.node(gateway) {
            Some(node) if tcsprotocol::gateway::is_gateway(&node.node_type) => {
            }
            Some(node) => {
                return Err(format!(
                    "\"{gateway}\" is a {} node, not a gateway node",
                    node.node_type
                ))
            }
            None => {
                return Err(format!("there is no node called \"{gateway}\""))
            }
        }

        let links = telemetry::of(graph).map_err(|refused| refused.why)?;
        let ours: Vec<Telemetered> = links
            .into_iter()
            .filter(|l| l.via == Via::Gateway(gateway.to_string()))
            .collect();
        if ours.is_empty() {
            return Err(format!(
                "\"{gateway}\" has nothing drawn into it, so nothing would \
                 ever arrive at it"
            ));
        }
        GatewayReceiver::binding(graph, gateway, ours)
    }

    /// Open the ground's end of every device that reports over the
    /// `tcspecial` section's `device_telemetry`: the devices nothing in the
    /// drawing touches, each at `dest_base` plus its node id.
    ///
    /// Gathered as one, named for the section, because it is the same thing to
    /// a caller: data, and which node it came from.
    ///
    /// # Arguments
    ///
    /// * `graph` - The configuration's graph.
    ///
    /// # Returns
    ///
    /// The ports gathered as one node, or `None` where no device reports
    /// that way.
    ///
    /// # Errors
    ///
    /// A message saying what is wrong with the telemetry links, or which
    /// port cannot be bound.
    pub fn open_device_telemetry(
        graph: &Graph,
    ) -> Result<Option<GatewayReceiver>, String> {
        let links = telemetry::of(graph).map_err(|refused| refused.why)?;
        let ours: Vec<Telemetered> = links
            .into_iter()
            .filter(|l| l.via == Via::DeviceTelemetry)
            .collect();
        if ours.is_empty() {
            return Ok(None);
        }
        GatewayReceiver::binding(graph, DEVICE_TELEMETRY, ours).map(Some)
    }

    /// Binds each link's ground end, as one node.
    ///
    /// # Arguments
    ///
    /// * `graph` - The configuration's graph, whose bus a link published on
    ///             one is read from.
    /// * `name`  - What the node is called.
    /// * `links` - The links whose ground ends it binds.
    ///
    /// # Returns
    ///
    /// The open node.
    ///
    /// # Errors
    ///
    /// A message saying which source's port cannot be bound, or why the
    /// bus's peer cannot be started.
    fn binding(
        graph: &Graph,
        name: &str,
        links: Vec<Telemetered>,
    ) -> Result<GatewayReceiver, String> {
        let mut ports = Vec::new();
        let mut counts = Vec::new();
        let mut apids = Vec::new();
        let mut layouts = Vec::new();
        let mut datum_bytes = 0;
        for link in links {
            counts.push(link.count());
            apids.push(link.apid);
            let layout = graph
                .node(&link.source)
                .and_then(|node| Layout::of_node(graph, node))
                .transpose()
                .map_err(|why| {
                    format!(
                        "\"{name}\": \"{}\" (consolidator): {why}",
                        link.source
                    )
                })?;
            layouts.push(layout.map(|(_, layout)| layout));
            let count = match link.count() {
                Some(_) => tcsprotocol::link_type::COUNT_BYTES,
                None => 0,
            };
            let header = match link.apid {
                Some(_) => ccsds::HEADER_BYTES,
                None => 0,
            };
            datum_bytes = datum_bytes.max(link.largest + count + header);
            // A link on a software bus has no ground socket of its own: the
            // bus's peer sends what is published under its message ID to a
            // socket it makes for it, as tcspecial would over UDP.
            let Some(ground) = link.ground() else {
                let msgid = link.msgid().unwrap_or_default();
                let peer = crate::bus::Ground::of(graph)?.ok_or_else(|| {
                    format!(
                        "\"{name}\": \"{}\" is published on a software bus \
                         the configuration does not state",
                        link.source
                    )
                })?;
                let socket = peer.receiving(msgid).map_err(|e| {
                    format!("\"{name}\": \"{}\": {e}", link.source)
                })?;
                ports.push((link.source, socket));
                continue;
            };
            let at = format!("{}:{}", ground.address, ground.port);
            let socket = UdpSocket::bind(&at).map_err(|e| {
                format!(
                    "\"{name}\": cannot listen for \"{}\" on {at}: {e}",
                    link.source
                )
            })?;
            ports.push((link.source, socket));
        }
        let fds = ports
            .iter()
            .map(|(_, socket)| Watch::new(socket.source(), Ready::READ))
            .collect();
        Ok(GatewayReceiver {
            name: name.to_string(),
            ports,
            counts,
            apids,
            layouts,
            fds,
            next: 0,
            gate: None,
            datum_bytes,
        })
    }

    /// How large a buffer [`GatewayReceiver::receive_into`] needs for any
    /// datum this node's sources can send: sized by the configuration, as
    /// the vehicle's buffers are.
    ///
    /// # Returns
    ///
    /// The bytes.
    pub fn datum_bytes(&self) -> usize {
        self.datum_bytes
    }

    /// Reads data only while the station is matched with the vehicle for
    /// listening, and counts every datum in `matched`.
    ///
    /// While the station is not matched every datum that arrives is dropped
    /// and counted, rather than read with a configuration that may not be
    /// the one that made it; each time a match begins, everything already
    /// queued on this node's sockets is dropped and counted first, since all
    /// of it was made before the match. A station that watches the vehicle's
    /// beacons gates every node it opens so; one that does not has nothing
    /// to gate by, and reads everything.
    ///
    /// # Arguments
    ///
    /// * `matched` - Whether the station is matched, which its beacon watch
    ///               keeps, and where what arrives is counted.
    pub fn gated_by(&mut self, matched: Matched) {
        // Allocates, once, as the node is gated: the match's list of
        // sockets to empty.
        for (_, socket) in &self.ports {
            matched.queued_on(socket.source());
        }
        self.gate = Some(matched);
    }

    /// The gateway node's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Lists the nodes whose data arrives here: those drawn into it, in the
    /// order they are drawn.
    ///
    /// # Returns
    ///
    /// Their names.
    pub fn sources(&self) -> Vec<&str> {
        self.ports
            .iter()
            .map(|(source, _)| source.as_str())
            .collect()
    }

    /// The source at this place in [`GatewayReceiver::sources`], which is what
    /// an [`Arrival`] names.
    pub fn source(&self, index: usize) -> Option<&str> {
        self.ports.get(index).map(|(source, _)| source.as_str())
    }

    /// The next datum to arrive from any source, and which source it is from.
    ///
    /// Waits up to `wait` for one, or for ever where `wait` is `None`; `None`
    /// back is the wait running out with nothing arrived.
    ///
    /// Allocates the datum and its source's name, each time: for a caller
    /// that keeps what it receives. A loop that does not,
    /// [`GatewayReceiver::receive_into`] a buffer it made before it started.
    ///
    /// # Arguments
    ///
    /// * `wait` - How long to wait for a datum, or `None` for ever.
    ///
    /// # Returns
    ///
    /// The datum, its source and whether it is held, or `None` where the
    /// wait ran out with nothing arrived.
    ///
    /// # Errors
    ///
    /// What [`GatewayReceiver::receive_into`] refuses.
    pub fn receive(
        &mut self,
        wait: Option<Duration>,
    ) -> Result<Option<Received>, String> {
        let mut datum = vec![0u8; self.datum_bytes];
        let Some(arrival) = self.receive_into(wait, &mut datum)? else {
            return Ok(None);
        };
        datum.truncate(arrival.length);
        Ok(Some(Received {
            source: self.source(arrival.source).unwrap_or_default().to_string(),
            data: datum,
        }))
    }

    /// [`GatewayReceiver::receive`], into `out`, allocating nothing: where the
    /// datum was put, and which source sent it.
    ///
    /// # Arguments
    ///
    /// * `wait` - How long to wait for a datum, or `None` for ever.
    /// * `out`  - Where the datum is put, from its start.
    ///
    /// # Returns
    ///
    /// Which source sent the datum, how long it is and whether it is held,
    /// or `None` where the wait ran out with nothing arrived. A string or
    /// bytes is put without the count it was sent after, and so is a
    /// consolidator's datum.
    ///
    /// # Errors
    ///
    /// A message where waiting or reading fails. A datum longer than `out`
    /// is refused, saying how long it was, rather than cut short: a buffer
    /// of [`DATUM_BYTES`] holds any. So is a string or bytes whose count
    /// does not say how long it is, and a consolidator's datum its layout
    /// cannot have made, naming the consolidator.
    pub fn receive_into(
        &mut self,
        wait: Option<Duration>,
        out: &mut [u8],
    ) -> Result<Option<Arrival>, String> {
        let deadline = wait.map(|wait| Instant::now() + wait);
        loop {
            let left = deadline.map(|deadline| {
                deadline.saturating_duration_since(Instant::now())
            });
            let Some(arrival) = self.next_arrival(left, out)? else {
                return Ok(None);
            };
            if let Some(matched) = self.gate.as_ref() {
                // Not matched: dropped and counted, and the wait goes on for
                // as long as it was asked to.
                if !matched.for_listening() {
                    matched.mismatched(1);
                    continue;
                }
            }
            let read = self
                .read_out(arrival, out)
                .and_then(|arrival| self.checked(arrival, out));
            if let Some(matched) = self.gate.as_ref() {
                match read {
                    Ok(_) => matched.processed(),
                    Err(_) => matched.malformed(),
                }
            }
            return read.map(Some);
        }
    }

    /// Checks a consolidator's datum against its layout, where its source
    /// is a consolidator.
    ///
    /// # Arguments
    ///
    /// * `arrival` - Where the datum is, after its count.
    /// * `out`     - The datum, from its start.
    ///
    /// # Returns
    ///
    /// The arrival, as it stands.
    ///
    /// # Errors
    ///
    /// A sentence, naming the consolidator, where the datum is not one its
    /// layout can have made: too short, too long, a value not of its
    /// input's type, or a count past an input's most.
    fn checked(&self, arrival: Arrival, out: &[u8]) -> Result<Arrival, String> {
        if let Some(layout) = self.layouts[arrival.source].as_ref() {
            layout.check(&out[..arrival.length]).map_err(|why| {
                format!(
                    "\"{}\": \"{}\" (consolidator): {why}",
                    self.name, self.ports[arrival.source].0
                )
            })?;
        }
        Ok(arrival)
    }

    /// Takes a datagram as its source sent it to the datum it carries: the
    /// whole of it, or what follows its CCSDS header where it has one, and
    /// for a string or bytes what follows its count, moved to the start of
    /// `out`.
    ///
    /// # Arguments
    ///
    /// * `arrival` - Where the datagram was put.
    /// * `out`     - The datagram, from its start.
    ///
    /// # Returns
    ///
    /// Where the datum is.
    ///
    /// # Errors
    ///
    /// A message naming the source where the datagram was cut short, its
    /// header is not one its link's packets carry, or a count does not say
    /// how long the datum is.
    fn read_out(
        &self,
        arrival: Arrival,
        out: &mut [u8],
    ) -> Result<Arrival, String> {
        let (source, _) = &self.ports[arrival.source];
        if arrival.length > out.len() {
            return Err(format!(
                "\"{}\": \"{source}\" sent {} bytes, which is more than \
                 the {} there was room for: receive into a buffer of \
                 datum_bytes(), the most its sources can send",
                self.name,
                arrival.length,
                out.len()
            ));
        }
        let header = match self.apids[arrival.source] {
            None => 0,
            Some(apid) => {
                ccsds::read_header(
                    &out[..arrival.length],
                    PacketType::Telemetry,
                    apid,
                )
                .map_err(|why| {
                    format!("\"{}\": \"{source}\": {why}", self.name)
                })?;
                ccsds::HEADER_BYTES
            }
        };
        let start = match self.counts[arrival.source] {
            None => header,
            Some(count) => {
                header
                    + uncounted(&out[header..arrival.length], count).map_err(
                        |why| format!("\"{}\": \"{source}\": {why}", self.name),
                    )?
            }
        };
        out.copy_within(start..arrival.length, 0);
        Ok(Arrival {
            source: arrival.source,
            length: arrival.length - start,
        })
    }

    /// The next datagram to arrive at any of this node's sockets, waiting up
    /// to `wait` for one, or for ever where it is `None`.
    ///
    /// # Arguments
    ///
    /// * `wait` - How long to wait, or `None` for ever.
    /// * `out`  - Where the datagram is put, from its start.
    ///
    /// # Returns
    ///
    /// Which source sent it and how long it was, which is more than `out`
    /// holds where it was cut short; `None` where the wait ran out.
    ///
    /// # Errors
    ///
    /// A message where waiting or reading fails.
    fn next_arrival(
        &mut self,
        wait: Option<Duration>,
        out: &mut [u8],
    ) -> Result<Option<Arrival>, String> {
        let ready = loop {
            // Each source is one of `self.ports`' sockets, which `fds` was
            // built from in `binding` and which nothing replaces or closes
            // while `self` lives. Waiting allocates nothing: the set is
            // made once.
            match tcsos::wait::wait(&mut self.fds, wait) {
                Ok(ready) => break ready,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => {
                    return Err(format!(
                        "\"{}\": waiting for data failed: {error}",
                        self.name
                    ))
                }
            }
        };
        if ready == 0 {
            return Ok(None);
        }

        // From the port after the last one that answered, round to it.
        let count = self.ports.len();
        for step in 0..count {
            let at = (self.next + step) % count;
            if !self.fds[at].got.read {
                continue;
            }
            let (source, socket) = &self.ports[at];
            // The datagram's length and not what fitted: one cut short is
            // told from one that happened to fill the buffer.
            let got = tcsos::net::receive_whole_length(socket, out);
            self.next = (at + 1) % count;
            let length = got.map_err(|e| {
                format!(
                    "\"{}\": reading what \"{source}\" sent failed: {e}",
                    self.name
                )
            })?;
            // Lost to a bit error, where a test asks the link to lose
            // packets: see crate::loss. Nothing arrived from it.
            if crate::loss::lost(length) {
                continue;
            }
            return Ok(Some(Arrival { source: at, length }));
        }
        Ok(None)
    }
}

impl Drop for GatewayReceiver {
    /// Takes this node's sockets off its match's list before they close, so
    /// that the descriptors' numbers, which the system may give to anything
    /// opened later, are never read from by the match.
    fn drop(&mut self) {
        if let Some(matched) = self.gate.as_ref() {
            for (_, socket) in &self.ports {
                matched.no_longer_queued_on(socket.source());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A datum as tcspecial sends it the ground from an untyped source,
    /// whose data is bytes: after the count of its bytes, in groups of seven
    /// bits.
    ///
    /// # Arguments
    ///
    /// * `data` - The datum.
    ///
    /// # Returns
    ///
    /// The datagram.
    fn sent(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        tcsprotocol::link_type::counted(data, Count::Groups, &mut out)
            .expect("counted");
        out
    }

    /// A datum whose count does not say how long it is is refused, naming
    /// its source, and nothing is put.
    #[test]
    fn a_datum_whose_count_is_wrong_is_refused() {
        let port = a_free_port();
        let mut gateway =
            GatewayReceiver::open(&graph(port), "ground").expect("it opens");
        UdpSocket::bind("127.0.0.1:0")
            .expect("the vehicle's socket")
            .send_to(b"\x09from a", ("127.0.0.1", port))
            .expect("sent");
        let why = gateway
            .receive(Some(Duration::from_secs(5)))
            .expect_err("a count of nine before six bytes");
        assert!(why.contains("\"a\"") && why.contains("count"), "{why}");
    }

    /// Finds a port nothing holds, for a base that puts a source's port on
    /// it.
    ///
    /// # Returns
    ///
    /// The port, free when it was looked at.
    fn a_free_port() -> u16 {
        UdpSocket::bind("127.0.0.1:0")
            .expect("a port")
            .local_addr()
            .expect("its address")
            .port()
    }

    /// Makes a configuration of two sources drawn into one gateway node.
    ///
    /// # Arguments
    ///
    /// * `port` - Where the `ground_base` puts the first source -- node
    ///            id 0, its name sorting before the gateway node's; the
    ///            second goes on the one after.
    ///
    /// # Returns
    ///
    /// The configuration's graph.
    fn graph(port: u16) -> Graph {
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("vehicle.ytcs");
        tcsos::fs::write(
            &path,
            format!(
                "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:{}\"
        world-in: [a, b]
devices:
  - type network:
      - device: a
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out: [ground.a]
      - device: b
        address: \"127.0.0.1:7002\"
        protocol: udp
        world-out: [ground.b]
",
                port
            ),
        )
        .expect("written");
        Graph::load(&path).expect("it reads")
    }

    /// Each datum comes back with the node that produced it, told apart by
    /// the port it arrived at.
    #[test]
    fn each_datum_says_which_node_sent_it() {
        let port = a_free_port();
        let mut gateway =
            GatewayReceiver::open(&graph(port), "ground").expect("it opens");
        assert_eq!(gateway.sources(), vec!["a", "b"]);

        let vehicle =
            UdpSocket::bind("127.0.0.1:0").expect("the vehicle's socket");
        vehicle
            .send_to(&sent(b"from a"), ("127.0.0.1", port))
            .expect("sent");
        vehicle
            .send_to(&sent(b"from b"), ("127.0.0.1", port + 1))
            .expect("sent");

        let mut got = Vec::new();
        for _ in 0..2 {
            let received = gateway
                .receive(Some(Duration::from_secs(5)))
                .expect("it reads")
                .expect("something arrived");
            got.push((received.source, received.data));
        }
        got.sort();
        assert_eq!(
            got,
            vec![
                ("a".to_string(), b"from a".to_vec()),
                ("b".to_string(), b"from b".to_vec())
            ]
        );
    }

    /// A consolidator's datum is handed out whole, named by the
    /// consolidator, as any node's is, and takes apart by its layout into
    /// each input's value; its inputs' sources are not among the node's.
    /// A datum its layout cannot have made is refused, naming the
    /// consolidator.
    #[test]
    fn a_consolidators_datum_arrives_whole() {
        let port = a_free_port();
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("vehicle.ytcs");
        tcsos::fs::write(
            &path,
            format!(
                "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:{port}\"
        world-in: [pack, label]
devices:
  - type network:
      - device: temp
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out-type: \"u16\"
        world-out: [pack.temp]
      - device: valve
        address: \"127.0.0.1:7002\"
        protocol: udp
        world-out-type: \"boolean\"
        world-out: [pack.valve]
      - device: label
        address: \"127.0.0.1:7003\"
        protocol: udp
        world-out-type: \"string(8)\"
        world-out: [pack.name, ground.label]
vehicle:
  - type compute:
      - compute: pack
        function: consolidator
        send: [all_new, moc]
        defaults: [temp=0, valve=0, name=\"\"]
        world-in: [temp, valve, name]
        world-out: [ground.pack]
"
            ),
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let mut gateway =
            GatewayReceiver::open(&graph, "ground").expect("it opens");
        let pack = gateway
            .sources()
            .iter()
            .position(|source| *source == "pack")
            .expect("the consolidator is a source");
        let mut drawn = gateway.sources();
        drawn.sort();
        assert_eq!(drawn, vec!["label", "pack"]);

        let vehicle =
            UdpSocket::bind("127.0.0.1:0").expect("the vehicle's socket");
        let at = gateway.ports[pack].1.local_addr().expect("its address");
        let layout = gateway.layouts[pack].clone().expect("a consolidation");
        let datagram = |datum: &[u8]| {
            let mut datagram = Vec::new();
            match gateway.counts[pack] {
                Some(count) => {
                    tcsprotocol::link_type::counted(datum, count, &mut datagram)
                        .expect("counted")
                }
                None => datagram.extend_from_slice(datum),
            }
            datagram
        };
        let mut datum = [0u8; 64];
        let used = layout
            .pack(&[&[0x12, 0x34], &[1], b"hot"], &mut datum)
            .expect("it packs");
        let packed = datum[..used].to_vec();
        vehicle.send_to(&datagram(&packed), at).expect("sent");
        vehicle.send_to(&datagram(&[0xff]), at).expect("sent");

        let mut next = || {
            gateway
                .receive(Some(Duration::from_secs(5)))
                .map(|received| received.map(|r| (r.source, r.data)))
        };
        let (source, data) = next().expect("it reads").expect("a datum");
        assert_eq!((source.as_str(), data.as_slice()), ("pack", &packed[..]));
        assert_eq!(
            layout.unpack(&data),
            Ok(vec![vec![0x12, 0x34], vec![1], b"hot".to_vec()])
        );
        let why = next().expect_err("one byte is too short");
        assert!(why.contains("\"pack\" (consolidator)"), "{why}");
    }

    /// An F´ gateway is opened as a ground link is, and what is drawn into
    /// it arrives at its bridge_base plus the source's id: what the F´
    /// bridge component, built on this through tcsmoc-c, receives.
    #[test]
    fn an_fprime_gateway_receives_at_its_bridge_base() {
        let port = a_free_port();
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("vehicle.ytcs");
        tcsos::fs::write(
            &path,
            format!(
                "gateways:
  - type gateway_fprime:
      - gateway: fsw
        bridge_base: \"127.0.0.1:{}\"
        fprime_id_base: \"0x3000\"
        world-in: [a]
devices:
  - type network:
      - device: a
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out: [fsw.a]
",
                port
            ),
        )
        .expect("written");
        let graph = Graph::load(&path).expect("it reads");
        let mut gateway =
            GatewayReceiver::open(&graph, "fsw").expect("it opens");
        assert_eq!(gateway.sources(), vec!["a"]);

        UdpSocket::bind("127.0.0.1:0")
            .expect("the vehicle's socket")
            .send_to(&sent(b"from a"), ("127.0.0.1", port))
            .expect("sent");
        let received = gateway
            .receive(Some(Duration::from_secs(5)))
            .expect("it reads")
            .expect("something arrived");
        assert_eq!(
            (received.source, received.data),
            ("a".to_string(), b"from a".to_vec())
        );
    }

    /// A gated node reads nothing while the station is not matched, and
    /// drops and counts it; at a match it drops and counts what was queued
    /// before reading on; and every datum is counted once.
    #[test]
    fn a_gated_node_reads_only_while_matched() {
        use crate::beacon::Stage;
        use tcsprotocol::ConfigDigest;

        let ours = ConfigDigest([0x5A; 32]);
        let port = a_free_port();
        let mut gateway =
            GatewayReceiver::open(&graph(port), "ground").expect("it opens");
        let matched = crate::matched::Matched::for_configuration(ours);
        gateway.gated_by(matched.clone());
        let vehicle =
            UdpSocket::bind("127.0.0.1:0").expect("the vehicle's socket");
        let send = |what: &[u8]| {
            vehicle
                .send_to(&sent(what), ("127.0.0.1", port))
                .expect("sent");
        };
        let mut datum = vec![0u8; DATUM_BYTES];
        let wait = Some(Duration::from_millis(200));

        // Not matched: what arrives is dropped and counted.
        send(b"before");
        assert_eq!(gateway.receive_into(wait, &mut datum), Ok(None));
        assert_eq!(matched.counts().mismatched, 1);

        // Queued while not matched, and dropped as the match begins, before
        // anything is read; what comes after it is read.
        send(b"queued");
        send(b"queued too");
        matched.beacon(false, Some(ours), Stage::Heard, false);
        assert_eq!(matched.counts().mismatched, 3, "dropped at the match");
        assert_eq!(gateway.receive_into(wait, &mut datum), Ok(None));
        send(b"matched");
        let arrival = gateway
            .receive_into(Some(Duration::from_secs(5)), &mut datum)
            .expect("it reads")
            .expect("read while matched");
        assert_eq!(&datum[..arrival.length], b"matched");

        // The match ends with a flagged beacon: nothing is read again.
        matched.beacon(true, Some(ours), Stage::Heard, false);
        send(b"flagged");
        assert_eq!(gateway.receive_into(wait, &mut datum), Ok(None));

        let counts = matched.counts();
        assert_eq!(counts.processed, 1);
        assert_eq!(counts.mismatched, 4);
        assert_eq!(counts.received(), 5, "every datum counted once");
        assert_eq!(counts.malformed, 0);
    }

    /// A wait that runs out says nothing arrived.
    #[test]
    fn a_wait_that_runs_out_is_nothing() {
        let mut gateway =
            GatewayReceiver::open(&graph(a_free_port()), "ground")
                .expect("it opens");
        assert_eq!(gateway.receive(Some(Duration::from_millis(50))), Ok(None));
    }

    /// The devices nothing touches are received too, named for the section.
    #[test]
    fn untouched_devices_are_received_over_device_telemetry() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        // The fixture of a device nothing is drawn from: the minimal
        // example as it was before it had a gateway.
        let mut graph = Graph::load(root.join("tests/undrawn/undrawn.ytcs"))
            .expect("it reads");
        // Somewhere free instead of the example's 6100.
        let port = a_free_port();
        let section = graph.tcspecial.as_mut().expect("a section");
        let mut flat = tcsprotocol::graph::parameters::flatten(section);
        flat.insert(
            "device_telemetry.dest_base".to_string(),
            tcsprotocol::Scalar::of(format!("127.0.0.1:{port}")),
        );
        *section = tcsprotocol::graph::parameters::nest(&flat);

        let mut ground = GatewayReceiver::open_device_telemetry(&graph)
            .expect("it opens")
            .expect("the sensor reports that way");
        assert_eq!(ground.name(), DEVICE_TELEMETRY);
        assert_eq!(ground.sources(), vec!["sensor"]);

        let vehicle =
            UdpSocket::bind("127.0.0.1:0").expect("the vehicle's socket");
        vehicle
            .send_to(&sent(b"reading"), ("127.0.0.1", port))
            .expect("sent");
        let received = ground
            .receive(Some(Duration::from_secs(5)))
            .expect("it reads")
            .expect("something arrived");
        assert_eq!(received.source, "sensor");
        assert_eq!(received.data, b"reading".to_vec());
    }

    /// Only a gateway node can be opened, and only one something is drawn into.
    #[test]
    fn what_cannot_be_opened_says_why() {
        let graph = graph(a_free_port());
        let said = GatewayReceiver::open(&graph, "a").expect_err("a device");
        assert!(said.contains("not a gateway node"), "{said}");
        let said =
            GatewayReceiver::open(&graph, "nowhere").expect_err("no such node");
        assert!(said.contains("no node called"), "{said}");
    }
}
