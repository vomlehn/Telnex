//! A simulated device that sends datagrams to where its handler waits.
//!
//! The one kind that has to speak first. A datagram connect sends nothing, so
//! a device waiting at an address is never spoken to, and a device produces
//! data because it is running rather than because it was asked -- so this end
//! reaches out and the handler is the end that binds. A device that is asked
//! or driven is spoken to first, and is the end that binds instead.
//!
//! See [`crate::device`] for the pacing, which is common to every kind.

use tcsos::net::UdpSocket;
use tcsos::sync::atomic::{AtomicBool, Ordering};
use tcsos::sync::Arc;
use tcsos::time::Instant;

use crate::device::{
    a_packet, could_not_simulate, ignore_this_request, lateness,
    send_in_segments, wait_out_packet, wait_while_running, DeviceConfig,
    DeviceStats, Pacing, Produce,
};

/// Run a simulated device reached over UDP.
///
/// The device speaks first and keeps speaking: from Start to Stop it sends a
/// packet every packet interval whether or not anything has been heard from
/// the handler. That is what a device does -- it produces data because it is
/// running, not because it was asked -- and it is why this end does not bind
/// the handler's address but reaches out to it.
///
/// It used to bind that address and answer whoever reached it, which meant
/// nothing was ever sent: a handler reaches its device by connecting, and a
/// UDP connect sends nothing, so the device heard nothing and stayed silent
/// while the handler waited for data that was waiting for it. Both ends sat
/// there with Start pressed and every counter at zero.
///
/// The socket is connected rather than merely aimed, so that a handler that
/// is not there is reported: a send to a port nothing is bound to comes back
/// refused instead of being quietly dropped, and the failed sends are what
/// the window shows as nothing moving.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
pub fn run_udp_node(
    config: DeviceConfig,
    running: Arc<AtomicBool>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let handler = format!("{}:{}", config.address, config.port);

    // A heater is the other way round. It sends nothing -- being driven is the
    // whole of what it is for -- so the vehicle cannot learn where it is from
    // a packet, and the vehicle's end sends to the address the configuration
    // gives instead. Then this end is the one that has to be findable, so it
    // waits at that address rather than reaching out from a port of its own.
    //
    // Which is the arrangement every UDP device had before, and the reason it
    // was wrong there is the reason it is right here: whichever end speaks
    // first binds nothing, and for a heater neither end would ever speak if
    // this one waited to be asked.
    if config.driven
        || config
            .attachment
            .as_ref()
            .is_some_and(crate::node::physical::Attachment::drives)
    {
        run_driven_udp_node(config, running, stats, &handler);
        return;
    }

    // And a device that is asked waits as a heater does, for the same
    // reason: the vehicle speaks first, with its trigger, at the address the
    // configuration gives, and the answer goes back to whoever asked. The
    // rule is the vehicle's own, so the two ends cannot disagree about it.
    let speaks_first =
        tcsprotocol::graph::interface::speaks_first(true, config.triggered);

    // What this end answers from. Nothing has to find a device that speaks
    // first at a particular port -- the handler learns where it is from the
    // first packet it gets -- so a file that says nothing gets any interface
    // and whatever port is free. A file that does say is obeyed: something
    // outside the simulation, a rule on a firewall or a capture being read
    // afterwards, may need to know which socket the device answers from.
    let mine = if speaks_first {
        format!(
            "{}:{}",
            config.own_address.as_deref().unwrap_or("0.0.0.0"),
            config.own_port.unwrap_or(0)
        )
    } else {
        handler.clone()
    };

    let socket = match UdpSocket::bind(&mine) {
        Ok(s) => s,
        Err(e) => {
            could_not_simulate(
                &config,
                format!("failed to bind the UDP device at {mine}: {e}"),
            );
            return;
        }
    };
    if speaks_first {
        if let Err(e) = socket.connect(&handler) {
            could_not_simulate(
                &config,
                format!("failed to reach the handler at {handler}: {e}"),
            );
            return;
        }
    }
    config.standing.made();
    // Who last asked, for a device that answers: where its answer goes.
    let mut asker = None;

    socket.set_nonblocking(true).ok();

    let mut rng = rand::thread_rng();
    // Packets that have gone, which the faults that are counted rather than
    // random ask about.
    let mut sent = 0u64;

    while running.load(Ordering::SeqCst) {
        let started = Instant::now();
        let pacing = Pacing::read(&config);

        // Whatever the handler has sent down. A device that speaks first is
        // connected, so this is the handler's data and nobody else's; one
        // that is asked answers whoever asked.
        let mut buf = vec![0u8; 4096];
        let mut asked = 0;
        if let Ok((n, from)) = socket.recv_from(&mut buf) {
            if n > 0 {
                asked = n;
                asker = Some(from);
                // A heater is driven by what arrives: the world is told
                // before the statistics are, so that nothing holds the stats
                // lock across the world's own.
                crate::node::physical::driven(
                    &config.attachment,
                    &config.name,
                    &buf[..n],
                );
                let mut guard = stats.lock().unwrap();
                guard.a_packet_has_come(&buf[..n]);
                guard.bytes_recv += n as u64;
            }
        }

        // And a packet of its own, asked for or not. Each segment is a
        // datagram, so a packet in four segments arrives as four reads at the
        // handler.
        if pacing.a_packet_is_due(config.triggered, asked)
            && !ignore_this_request(&config, &mut rng)
        {
            let late = lateness(&config, &mut rng);
            let packet = match a_packet(&config, &pacing, sent, &mut rng) {
                Produce::Send(packet) => packet,
                // Dropped, or gone quiet: nothing goes, and nothing
                // is counted, because nothing moved.
                Produce::Nothing => Vec::new(),
            };
            // However late this one is being made, before it goes.
            wait_while_running(late, &running);
            let (bytes, whole) = send_in_segments(
                &packet,
                pacing.segment_size,
                pacing.segment_interval,
                &running,
                &mut |segment| match asker {
                    Some(to) if !speaks_first => socket.send_to(segment, to),
                    _ => socket.send(segment),
                },
            );

            if bytes > 0 {
                let mut guard = stats.lock().unwrap();
                guard.bytes_sent += bytes;
                if whole {
                    guard.a_packet_has_gone(&packet);
                    sent += 1;
                }
            }
        }

        // A device signalling a decision is woken by the decision
        // changing, so that the vehicle hears of a touchdown when it
        // happens; every other waits out its interval.
        let until = started + pacing.packet_interval;
        let changed = pacing.sending
            && config
                .attachment
                .as_ref()
                .is_some_and(|a| a.await_change(until, &running));
        if !changed {
            wait_out_packet(&pacing, started, &running);
        }
    }
}

/// Plays an actuator: a device the vehicle drives and never reads.
///
/// The loop is the ordinary one with the sending taken out: whatever the
/// vehicle writes is counted and acted on, and nothing goes the other way.
/// The pacing is still the file's, and for a device that sends nothing it
/// means the one thing left -- how often it looks for what the vehicle
/// decided.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
/// * `at`      - The address to bind, which the vehicle's end sends to.
fn run_driven_udp_node(
    config: DeviceConfig,
    running: Arc<AtomicBool>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
    at: &str,
) {
    let socket = match UdpSocket::bind(at) {
        Ok(s) => s,
        Err(e) => {
            could_not_simulate(
                &config,
                format!("failed to wait for the vehicle at {at}: {e}"),
            );
            return;
        }
    };
    socket.set_nonblocking(true).ok();
    config.standing.made();

    while running.load(Ordering::SeqCst) {
        let started = Instant::now();
        let pacing = Pacing::read(&config);

        // Everything that has arrived, and not one datagram a pass. A
        // decision is not a reading: what the vehicle sends is what the
        // device should be *now*, so an older one is superseded rather than
        // queued. Taking one a pass means a vehicle deciding faster than this
        // device looks fills the socket and the device acts on a decision
        // that is older every pass -- a heater that goes on when it is told
        // to and stays on through every later word to the contrary.
        //
        // So the queue is drained and the last word wins. Each is applied in
        // turn because each is a real thing the vehicle said, and the world
        // is advanced by each, which over the no time between them changes
        // nothing but keeps one rule for how a decision is acted on.
        let mut buf = vec![0u8; 4096];
        // From whoever sent it. The vehicle's end of this link is a port it
        // was given rather than one the file names, so there is nothing to
        // check an address against.
        while let Ok((n, _from)) = socket.recv_from(&mut buf) {
            if n == 0 {
                break;
            }
            // The world is told before the statistics are, so that nothing
            // holds the stats lock across the world's own. Where the panel has
            // the device disabled, what arrives is counted, as every simulated
            // device counts it, and kept as the latest, and the part stays
            // off: see `crate::node::physical::Power`.
            crate::node::physical::driven(
                &config.attachment,
                &config.name,
                &buf[..n],
            );
            let mut guard = stats.lock().unwrap();
            guard.a_packet_has_come(&buf[..n]);
            guard.bytes_recv += n as u64;
        }

        wait_out_packet(&pacing, started, &running);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DeviceProtocol, SimulatedDevice};
    use tcsos::sync::atomic::AtomicU32;
    use tcsos::time::Duration;
    use tcsprotocol::Faults;
    use tcsprotocol::Timestamp;

    /// A UDP device sends because it is running, not because it was asked.
    ///
    /// Nothing speaks to it here: the handler's end only waits at the address
    /// the device was configured to reach, and the packets arrive anyway.
    /// That is the whole of what Start means, and it is what the device did
    /// not do before -- it bound the handler's address and answered whoever
    /// reached it, and since a handler reaches a UDP device by connecting,
    /// which sends nothing, it was never spoken to and never sent.
    ///
    /// The packet arrives as the segments the settings ask for, one datagram
    /// each, which is where the division is visible: three segments are three
    /// reads at the handler's end.
    #[test]
    fn a_udp_device_sends_unprompted_as_the_segments_asked_for() {
        // The handler's end of the link, which is the end that waits.
        let handler =
            UdpSocket::bind("127.0.0.1:0").expect("a socket for the handler");
        let at = handler.local_addr().expect("its address");
        handler
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");

        let mut device = SimulatedDevice::new(DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol: DeviceProtocol::Udp,
            address: at.ip().to_string(),
            port: at.port(),
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(5)),
            packet_interval_ms: Arc::new(AtomicU32::new(200)),
            segment_interval_ms: Arc::new(AtomicU32::new(40)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            triggered: false,
        });
        device.start().expect("the device starts");

        // Enough for two packets, whichever segment of one arrives first.
        let mut buf = [0u8; 64];
        let mut datagrams: Vec<(usize, Instant)> = Vec::new();
        while datagrams.len() < 6 {
            let (n, _) = handler.recv_from(&mut buf).expect("a segment");
            datagrams.push((n, Instant::now()));
        }

        // Stopped first, which waits for its count: see `stop`.
        device.stop();
        let stats = device.stats();

        let sizes: Vec<usize> = datagrams.iter().map(|(n, _)| *n).collect();

        // Line up on a packet boundary -- the short segment ends a packet --
        // and look at the packet after it.
        let ended = sizes.iter().position(|&n| n == 2).unwrap_or_else(|| {
            panic!("no segment was the short last one: {sizes:?}")
        });
        assert_eq!(
            &sizes[ended + 1..ended + 4],
            &[5, 5, 2][..],
            "twelve bytes in fives did not arrive as 5, 5 and 2: {sizes:?}"
        );

        // Timed as they arrive, which is not quite when they were sent: a
        // segment taken late by a busy test machine arrives closer to the one
        // after it than the device sent them. So the packet is timed whole,
        // from its first segment to its last -- two intervals of 40 ms -- and
        // given 20 ms for the machine, which still tells segments paced from
        // segments sent together, a few microseconds apart.
        let spanned = datagrams[ended + 3].1 - datagrams[ended + 1].1;
        assert!(
            spanned >= Duration::from_millis(60),
            "a packet's three segments arrived within {spanned:?}, not paced \
             40 ms apart"
        );

        assert!(
            stats.packets_sent >= 1 && stats.bytes_sent >= 12,
            "a packet of three segments counts as one packet of twelve bytes, \
             not {} of {}",
            stats.packets_sent,
            stats.bytes_sent
        );
    }

    /// A device that is asked waits where the configuration says it is, and
    /// answers whoever asked.
    ///
    /// The vehicle sends its trigger there before the device has said
    /// anything, from a port of its own: the trigger is the first word, so
    /// the device is the end that has to be found.
    #[test]
    fn an_asked_udp_device_waits_where_it_is_and_answers_the_asker() {
        // A port to stand the device at, taken and given back.
        let at = UdpSocket::bind("127.0.0.1:0")
            .and_then(|taken| taken.local_addr())
            .expect("a free port");
        let mut device = SimulatedDevice::new(DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol: DeviceProtocol::Udp,
            address: at.ip().to_string(),
            port: at.port(),
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(12)),
            packet_interval_ms: Arc::new(AtomicU32::new(10)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            triggered: true,
        });
        device.start().expect("the device starts");

        // The vehicle's end, asking until the device is up to hear it.
        let (vehicle, _) = handler_end(Duration::from_millis(100));
        let mut buf = [0u8; 64];
        let deadline = Instant::now() + Duration::from_secs(5);
        let answer = loop {
            vehicle.send_to(b"READ", at).expect("the trigger goes");
            match vehicle.recv_from(&mut buf) {
                Ok((n, from)) => break (n, from),
                Err(_) if Instant::now() < deadline => continue,
                Err(e) => panic!("the device never answered: {e}"),
            }
        };
        device.stop();

        assert_eq!(answer.0, 12, "a packet of twelve bytes, in one segment");
        assert_eq!(answer.1, at, "the answer should come from where it waits");
    }

    /// A device at the handler's address, with faults.
    fn faulty(at: tcsos::net::SocketAddr, faults: Faults) -> SimulatedDevice {
        answering_from(at, faults, None, None)
    }

    /// Makes a device at the handler's address, answering from the socket
    /// given, sending twelve-byte packets every 20 ms.
    ///
    /// # Arguments
    ///
    /// * `at`          - The handler's address.
    /// * `faults`      - The faults it is to inject.
    /// * `own_address` - The address it sends from, if not one of its own
    ///                   choosing.
    /// * `own_port`    - The port it sends from, likewise.
    ///
    /// # Returns
    ///
    /// The device, not yet started.
    fn answering_from(
        at: tcsos::net::SocketAddr,
        faults: Faults,
        own_address: Option<String>,
        own_port: Option<u16>,
    ) -> SimulatedDevice {
        SimulatedDevice::new(DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol: DeviceProtocol::Udp,
            address: at.ip().to_string(),
            port: at.port(),
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered: false,
            faults,
            own_address,
            own_port,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(12)),
            packet_interval_ms: Arc::new(AtomicU32::new(20)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
        })
    }

    /// Makes a handler's end of the link, waiting with a deadline.
    ///
    /// # Arguments
    ///
    /// * `wait` - How long a read waits before it fails.
    ///
    /// # Returns
    ///
    /// The socket, bound on loopback, and its address.
    ///
    /// # Panics
    ///
    /// If it cannot be bound or given the timeout.
    fn handler_end(wait: Duration) -> (UdpSocket, tcsos::net::SocketAddr) {
        let handler =
            UdpSocket::bind("127.0.0.1:0").expect("a socket for the handler");
        let at = handler.local_addr().expect("its address");
        handler
            .set_read_timeout(Some(wait))
            .expect("a read timeout");
        (handler, at)
    }

    /// What a device says of itself says which device it is.
    ///
    /// A run of four devices whose messages said only "failed to reach the
    /// handler" left the reader to work out which from the order they came
    /// in. The name is the device configuration's, which is the name every
    /// other part of the system uses for it -- a panel, a log line of
    /// tcspecial's, and the list a panel's Configuration button shows.
    #[test]
    fn a_device_says_which_device_it_is() {
        // Nothing is listening at this address and nothing will be, so the
        // device cannot reach a handler and says so.
        let nowhere = UdpSocket::bind("127.0.0.1:0")
            .expect("a port to take and give back");
        let at = nowhere.local_addr().expect("its address");
        drop(nowhere);

        let config = DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "serial-line".to_string(),
            protocol: DeviceProtocol::Udp,
            address: at.ip().to_string(),
            port: at.port(),
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered: false,
            faults: Faults::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(12)),
            packet_interval_ms: Arc::new(AtomicU32::new(20)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
        };

        // The name reaches the thread that does the talking, which is the
        // thing this is about: the configuration a device is run from
        // carries it, so every message in that thread can say it.
        assert_eq!(config.name, "serial-line");
        let mut device = SimulatedDevice::new(config);
        assert_eq!(device.name(), "serial-line");
        device.start().expect("the device starts");
        device.stop();
    }

    /// A device told which socket to answer from answers from it.
    ///
    /// Nothing in the link needs it -- the handler learns where the device
    /// is from the first packet it gets -- but something outside the
    /// simulation may: a rule on a firewall, or a capture being read
    /// afterwards. The handler's end sees which socket a datagram came from,
    /// which is how this is checked.
    #[test]
    fn a_device_answers_from_the_socket_it_was_given() {
        let (handler, at) = handler_end(Duration::from_secs(5));

        // A port nothing else is on, found by binding and letting go.
        let spare = UdpSocket::bind("127.0.0.1:0").expect("a spare port");
        let mine = spare.local_addr().expect("its address").port();
        drop(spare);

        let mut device = answering_from(
            at,
            Faults::default(),
            Some("127.0.0.1".to_string()),
            Some(mine),
        );
        device.start().expect("the device starts");

        let mut buf = [0u8; 64];
        let (_, from) = handler.recv_from(&mut buf).expect("a packet");
        device.stop();

        assert_eq!(
            from.port(),
            mine,
            "the device answered from {} rather than the {mine} it was given",
            from.port()
        );
    }

    /// The stats carry when the last packet went, not just how many.
    ///
    /// Taken at the moment the packet goes rather than when the window next
    /// looks, which is what makes the panel's time the time of the transfer:
    /// a time stamped by the refresh would creep forward on a device that
    /// had stopped sending.
    #[test]
    fn a_sent_packet_is_timed_as_well_as_counted() {
        let (handler, at) = handler_end(Duration::from_secs(5));
        let mut device = faulty(at, Faults::default());

        let before = Timestamp::now();
        device.start().expect("the device starts");

        let mut buf = [0u8; 64];
        handler.recv_from(&mut buf).expect("a packet");
        // The sending thread stamps the stats after the write, so give it the
        // moment between the two.
        let deadline = Instant::now() + Duration::from_secs(5);
        let sent = loop {
            let sample = device.stats().last_sent;
            match sample.time {
                Some(_) => break sample,
                None if Instant::now() < deadline => {
                    tcsos::thread::sleep(Duration::from_millis(10))
                }
                None => panic!("a packet arrived and nothing recorded when"),
            }
        };
        let after = Timestamp::now();
        device.stop();

        let went = sent.time.expect("a time, having just been matched");
        assert!(
            (before..=after).contains(&went),
            "a packet sent between {before} and {after} was timed at {}",
            went.micros
        );

        // And what went: the head of the packet, and its whole length, which
        // is what lets the panel say a packet was longer than what it shows.
        assert_eq!(
            sent.total, 12,
            "a packet of twelve bytes was sampled as {} bytes",
            sent.total
        );
        assert_eq!(
            &buf[..sent.data().len()],
            sent.data(),
            "the sample is not the bytes that arrived"
        );
        assert!(
            device.stats().last_recv.is_empty(),
            "nothing was sent to this device, so it has no received line"
        );
    }

    /// And when the last one arrived, which is the other row of the panel.
    ///
    /// The handler's end learns where the device is from the packet it gets,
    /// a datagram's sender being the only statement of where it came from, so
    /// this is also the only order in which the two can be timed: the device
    /// speaks, and then can be spoken to.
    #[test]
    fn a_received_packet_is_timed_too() {
        let (handler, at) = handler_end(Duration::from_secs(5));
        let mut device = faulty(at, Faults::default());

        let before = Timestamp::now();
        device.start().expect("the device starts");

        let mut buf = [0u8; 64];
        let (_, from) = handler.recv_from(&mut buf).expect("a packet");
        handler.send_to(b"ASK", from).expect("the handler asks");

        let deadline = Instant::now() + Duration::from_secs(5);
        let received = loop {
            let sample = device.stats().last_recv;
            match sample.time {
                Some(_) => break sample,
                None if Instant::now() < deadline => {
                    tcsos::thread::sleep(Duration::from_millis(10))
                }
                None => panic!("the device was spoken to and recorded no time"),
            }
        };
        let after = Timestamp::now();
        device.stop();

        let came = received.time.expect("a time, having just been matched");
        assert!(
            (before..=after).contains(&came),
            "a packet received between {before} and {after} was timed at {}",
            came.micros
        );
        assert_eq!(
            received.data(),
            b"ASK",
            "the sample is not what the handler sent"
        );
    }

    /// Every packet dropped is a running device that sends nothing.
    ///
    /// Which is the point of the fault: the simulator is up, the handler is
    /// started, the link is fine, and the data does not come. Nothing is
    /// counted either -- a dropped packet never existed, so counting it as
    /// sent would make the statistics disagree with the handler's about what
    /// moved, and the statistics are what tell the two apart.
    #[test]
    fn a_device_dropping_everything_sends_nothing() {
        let (handler, at) = handler_end(Duration::from_millis(500));
        let mut device = faulty(
            at,
            Faults {
                drop_percent: 100,
                ..Faults::default()
            },
        );
        device.start().expect("the device starts");

        // Many packet intervals' worth of waiting.
        let mut buf = [0u8; 64];
        let heard = handler.recv_from(&mut buf);
        // Stopped first, which waits for its count: see `stop`.
        device.stop();
        let stats = device.stats();

        assert!(
            heard.is_err(),
            "a device dropping every packet sent {:?}",
            heard.map(|(n, _)| n)
        );
        assert_eq!(
            (stats.packets_sent, stats.bytes_sent),
            (0, 0),
            "a dropped packet was counted as sent"
        );
    }

    /// A truncated packet arrives short, and arrives.
    ///
    /// The handler is left holding part of a packet, which is the case its
    /// own framing has to notice. Short and never empty: a packet of nothing
    /// is the dropping fault rather than this one, and a handler that saw an
    /// empty datagram would be reading a different fault than the one asked
    /// for.
    #[test]
    fn a_truncated_packet_arrives_short_of_its_size() {
        let (handler, at) = handler_end(Duration::from_secs(5));
        let mut device = faulty(
            at,
            Faults {
                truncate_percent: 100,
                ..Faults::default()
            },
        );
        device.start().expect("the device starts");

        // A segment size equal to the packet size makes each packet one
        // datagram, so a datagram's length is a packet's length.
        let mut buf = [0u8; 64];
        let mut lengths = Vec::new();
        while lengths.len() < 5 {
            let (n, _) = handler.recv_from(&mut buf).expect("a packet");
            lengths.push(n);
        }
        device.stop();

        assert!(
            lengths.iter().all(|&n| (1..12).contains(&n)),
            "a truncated packet of twelve bytes arrived as {lengths:?}: every \
             one of these should be short of twelve and none of them empty"
        );
    }

    /// A device told to go quiet after so many packets goes quiet, and stays
    /// that way.
    ///
    /// The link is still up and the handler is still waiting: what a stopped
    /// instrument looks like from the other end, and what a handler reporting
    /// no data has to be told apart from a handler that was never started.
    #[test]
    fn a_device_going_silent_sends_that_many_and_no_more() {
        let (handler, at) = handler_end(Duration::from_secs(5));
        let mut device = faulty(
            at,
            Faults {
                silent_after: 3,
                ..Faults::default()
            },
        );
        device.start().expect("the device starts");

        let mut buf = [0u8; 64];
        for which in 1..=3 {
            handler.recv_from(&mut buf).unwrap_or_else(|e| {
                panic!("packet {which} of three never came: {e}")
            });
        }

        // Then silence, for many more intervals than the three took.
        handler
            .set_read_timeout(Some(Duration::from_millis(400)))
            .expect("a read timeout");
        let after = handler.recv_from(&mut buf);
        // Stopped first, which waits for its count: see `stop`.
        device.stop();
        let stats = device.stats();

        assert!(
            after.is_err(),
            "a device silent after three packets sent a fourth"
        );
        assert_eq!(
            stats.packets_sent, 3,
            "a device silent after three packets sent {}",
            stats.packets_sent
        );
    }

    /// Stop stops it. The sending is what Start began and what Stop ends, so
    /// nothing arrives afterwards however long the handler's end waits.
    #[test]
    fn a_stopped_udp_device_sends_nothing_more() {
        let handler =
            UdpSocket::bind("127.0.0.1:0").expect("a socket for the handler");
        let at = handler.local_addr().expect("its address");
        handler
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");

        let mut device = SimulatedDevice::new(DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol: DeviceProtocol::Udp,
            address: at.ip().to_string(),
            port: at.port(),
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(8)),
            segment_size: Arc::new(AtomicU32::new(8)),
            packet_interval_ms: Arc::new(AtomicU32::new(50)),
            segment_interval_ms: Arc::new(AtomicU32::new(50)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            triggered: false,
        });
        device.start().expect("the device starts");

        let mut buf = [0u8; 64];
        handler.recv_from(&mut buf).expect("a packet while running");

        // stop() does not return until the sending thread has joined, so
        // anything still in flight is already in the socket by now.
        device.stop();
        while handler.recv_from(&mut buf).is_ok() {}

        // Several packet intervals' worth of silence.
        handler
            .set_read_timeout(Some(Duration::from_millis(400)))
            .expect("a read timeout");
        let after_stop = handler.recv_from(&mut buf);
        assert!(
            after_stop.is_err(),
            "a stopped device sent {:?}",
            after_stop.map(|(n, _)| n)
        );
    }
}
