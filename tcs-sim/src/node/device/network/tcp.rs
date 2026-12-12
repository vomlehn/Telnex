//! A simulated device at the far end of a stream.
//!
//! The handler connects and this end listens, which is what a stream allows:
//! the connection itself says who is at the other end. Nothing is sent until
//! there is a connection to send it on -- there is nowhere to put it -- and
//! from then on a packet goes every packet interval whether anything has been
//! received or not.
//!
//! See [`crate::device`] for the pacing, which is common to every kind.

use std::io::{Read, Write};
use tcsos::net::{TcpListener, TcpStream};
use tcsos::sync::atomic::{AtomicBool, Ordering};
use tcsos::sync::Arc;
use tcsos::time::Instant;

use crate::device::{
    a_packet, could_not_simulate, hangs_up, hung_up, ignore_this_request,
    lateness, send_in_segments, wait_out_packet, wait_while_running, works,
    DeviceConfig, DeviceStats, Pacing, Produce,
};

/// Runs a simulated device reached over TCP, which listens where the
/// handler connects.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
pub fn run_tcp_node(
    config: DeviceConfig,
    running: Arc<AtomicBool>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let addr = format!("{}:{}", config.address, config.port);

    // Try to bind as server
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            could_not_simulate(
                &config,
                format!("failed to bind the TCP listener: {e}"),
            );
            return;
        }
    };

    listener.set_nonblocking(true).ok();
    // Listening, which is what a handler connecting to it needs.
    config.standing.made();

    let mut connection: Option<TcpStream> = None;
    let mut rng = rand::thread_rng();
    // Packets that have gone, which the faults that are counted rather than
    // random ask about.
    let mut sent = 0u64;

    while running.load(Ordering::SeqCst) {
        let started = Instant::now();
        let pacing = Pacing::read(&config);

        // Accept a connection, but not while the device is off: there is
        // no part at its end to answer.
        if connection.is_none() && works(&config, sent) {
            if let Ok((stream, _)) = listener.accept() {
                stream.set_nonblocking(true).ok();
                connection = Some(stream);
            }
        }

        if let Some(ref mut stream) = connection {
            // Read first, so that a trigger is answered in the pass it
            // arrives in rather than the one after.
            let mut asked = 0;
            let mut buf = vec![0u8; 4096];
            if let Ok(n) = stream.read(&mut buf) {
                if n > 0 {
                    asked = n;
                    let mut guard = stats.lock().unwrap();
                    guard.a_packet_has_come(&buf[..n]);
                    guard.bytes_recv += n as u64;
                }
            }

            if pacing.a_packet_is_due(config.triggered, asked)
                && !ignore_this_request(&config, &mut rng)
            {
                let late = lateness(&config, &mut rng);
                let packet = match a_packet(&config, &pacing, sent, &mut rng) {
                    Produce::Send(packet) => packet,
                    // Dropped, or gone quiet: nothing goes, and nothing is
                    // counted, because nothing moved.
                    Produce::Nothing => Vec::new(),
                };
                // However late this one is being made, before it goes.
                wait_while_running(late, &running);
                let (bytes, whole) = send_in_segments(
                    &packet,
                    pacing.segment_size,
                    pacing.segment_interval,
                    &running,
                    &mut |segment| stream.write(segment),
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

            // And hanging up, for a device told to. Dropping the stream
            // closes it, which the handler sees as the end of its link; the
            // next pass listens again, so a device that hung up is one that
            // can be reconnected to rather than one that has gone for good.
            if hangs_up(&config, sent) {
                if config.depends.as_ref().is_some_and(|d| d.was_off()) {
                    eprintln!(
                        "{}: hanging up, its power or its temperature out of \
                         its range",
                        config.name
                    );
                } else {
                    eprintln!(
                        "{}: hanging up after {sent} packets",
                        config.name
                    );
                }
                connection = None;
                sent = 0;
                hung_up(&config);
            }
        }

        wait_out_packet(&pacing, started, &running);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DeviceProtocol, SimulatedDevice};
    use tcsos::net::TcpStream;
    use tcsos::sync::atomic::AtomicU32;
    use tcsos::time::Duration;
    use tcsprotocol::Faults;

    /// Makes a working simulated TCP device on 127.0.0.1, sending twelve-byte
    /// packets.
    ///
    /// # Arguments
    ///
    /// * `port`        - The port it listens on.
    /// * `triggered`   - Whether it answers requests rather than sending on its
    ///                   own.
    /// * `interval_ms` - Its packet and segment intervals, in ms.
    ///
    /// # Returns
    ///
    /// The device, not yet started.
    fn device_at(
        port: u16,
        triggered: bool,
        interval_ms: u32,
    ) -> SimulatedDevice {
        faulty_device_at(port, triggered, interval_ms, Faults::default())
    }

    /// Makes a simulated TCP device with faults, on 127.0.0.1, sending
    /// twelve-byte packets.
    ///
    /// # Arguments
    ///
    /// * `port`        - The port it listens on.
    /// * `triggered`   - Whether it answers requests rather than sending on its
    ///                   own.
    /// * `interval_ms` - Its packet and segment intervals, in ms.
    /// * `faults`      - The faults it is to inject.
    ///
    /// # Returns
    ///
    /// The device, not yet started.
    fn faulty_device_at(
        port: u16,
        triggered: bool,
        interval_ms: u32,
        faults: Faults,
    ) -> SimulatedDevice {
        SimulatedDevice::new(config_at(port, triggered, interval_ms, faults))
    }

    /// The configuration of a simulated TCP device with faults, on
    /// 127.0.0.1, sending twelve-byte packets.
    ///
    /// # Arguments
    ///
    /// * `port`        - The port it listens on.
    /// * `triggered`   - Whether it answers requests rather than sending on its
    ///                   own.
    /// * `interval_ms` - Its packet and segment intervals, in ms.
    /// * `faults`      - The faults it is to inject.
    ///
    /// # Returns
    ///
    /// Its configuration, depending on nothing in the world.
    fn config_at(
        port: u16,
        triggered: bool,
        interval_ms: u32,
        faults: Faults,
    ) -> DeviceConfig {
        DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol: DeviceProtocol::Tcp,
            address: "127.0.0.1".to_string(),
            port,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered,
            faults,
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(12)),
            packet_interval_ms: Arc::new(AtomicU32::new(interval_ms)),
            segment_interval_ms: Arc::new(AtomicU32::new(interval_ms)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
        }
    }

    /// Finds a loopback TCP port that is free.
    ///
    /// # Returns
    ///
    /// A port that was free a moment ago.
    ///
    /// # Panics
    ///
    /// If no port can be bound.
    fn a_free_port() -> u16 {
        let socket =
            tcsos::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        socket.local_addr().expect("its address").port()
    }

    /// A triggered device answers a request and says nothing otherwise.
    ///
    /// Which is the whole of what the kind means. A device that answered on
    /// a clock as well would be two kinds at once, and the file that
    /// described it would have no way to say which rate was which.
    #[test]
    fn a_triggered_device_answers_a_request_and_nothing_else() {
        let port = a_free_port();
        // An interval is passed and must be ignored: for a triggered device
        // the simulator configuration may not state one, and this stands for
        // what a stale one would do.
        let mut device = device_at(port, true, 50);
        device.start().expect("the device starts");

        // Connect, as the handler does.
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut handler = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(stream) => break stream,
                Err(_) if Instant::now() < deadline => {
                    tcsos::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("the device never listened: {e}"),
            }
        };
        handler
            .set_read_timeout(Some(Duration::from_millis(300)))
            .expect("a read timeout");

        // Silence, for several of the intervals it was given.
        let mut buf = [0u8; 64];
        assert!(
            handler.read(&mut buf).is_err(),
            "a triggered device sent without being asked"
        );

        // Then a request, and exactly one packet of answer.
        handler.write_all(b"READ\r").expect("the handler asks");
        handler
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");

        let mut got = Vec::new();
        while got.len() < 12 {
            let n = handler.read(&mut buf).expect("an answer");
            assert_ne!(n, 0, "the device closed the connection");
            got.extend_from_slice(&buf[..n]);
        }
        assert_eq!(
            got.len(),
            12,
            "a request was answered with {} bytes",
            got.len()
        );

        // And silence again: one request, one answer.
        handler
            .set_read_timeout(Some(Duration::from_millis(300)))
            .expect("a read timeout");
        assert!(
            handler.read(&mut buf).is_err(),
            "a triggered device answered a request it was not sent"
        );

        // Stopped first, which waits for its count: see `stop`.
        device.stop();
        let stats = device.stats();
        assert_eq!(stats.packets_sent, 1, "one request, one packet");
        assert!(stats.packets_recv >= 1, "the request was not counted");
    }

    /// Connects to the device, as a handler does, waiting up to five
    /// seconds for it to listen.
    ///
    /// # Arguments
    ///
    /// * `port` - The loopback port it listens on.
    ///
    /// # Returns
    ///
    /// The connected stream.
    ///
    /// # Panics
    ///
    /// If it never listens.
    fn connect_to(port: u16) -> TcpStream {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(stream) => return stream,
                Err(_) if Instant::now() < deadline => {
                    tcsos::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("the device never listened: {e}"),
            }
        }
    }

    /// A device told to hang up after so many packets ends the link, and
    /// listens again.
    ///
    /// The handler sees the end of its stream -- a read of nought bytes,
    /// which is not a timeout and not an error -- after the packets it was
    /// promised. That it can then connect again is the other half: a device
    /// that hung up is one whose handler has to reconnect, not one that has
    /// gone for the rest of the run, and a handler with no second chance
    /// could not be made to take it.
    #[test]
    fn a_device_hanging_up_ends_the_link_and_listens_again() {
        let port = a_free_port();
        let mut device = faulty_device_at(
            port,
            false,
            20,
            Faults {
                close_after: 2,
                ..Faults::default()
            },
        );
        device.start().expect("the device starts");

        let mut handler = connect_to(port);
        handler
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");

        // Read until the far end goes: the two packets arrive first, in
        // however many reads the stream cares to give them.
        let mut buf = [0u8; 64];
        let mut bytes = 0;
        loop {
            let n = handler
                .read(&mut buf)
                .expect("a packet or the end of the link");
            if n == 0 {
                break;
            }
            bytes += n;
            assert!(
                bytes <= 24,
                "a device hanging up after two packets of twelve sent {bytes} \
                 bytes"
            );
        }
        assert_eq!(bytes, 24, "the link ended before the two packets did");

        // And again, on a link it accepted after hanging up the first.
        let mut second = connect_to(port);
        second
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");
        let n = second
            .read(&mut buf)
            .expect("a packet on the link that followed the hang-up");
        assert_ne!(n, 0, "the device hung up on a link it had just accepted");

        device.stop();
    }

    /// And a periodic device on the same loop still sends on its own, which
    /// is what the mode has to leave alone.
    #[test]
    fn a_periodic_device_still_sends_unasked() {
        let port = a_free_port();
        let mut device = device_at(port, false, 50);
        device.start().expect("the device starts");

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut handler = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(stream) => break stream,
                Err(_) if Instant::now() < deadline => {
                    tcsos::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("the device never listened: {e}"),
            }
        };
        handler
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");

        let mut buf = [0u8; 64];
        let n = handler.read(&mut buf).expect("a packet, unasked");
        assert_ne!(n, 0);

        device.stop();
    }

    /// A stream device browned out hangs up, takes no connection while it
    /// is off, and takes one and sends again once its voltage is back.
    #[test]
    fn a_browned_out_stream_hangs_up_and_comes_back() {
        use crate::node::physical::depends::Dependence;
        use crate::node::physical::tests::world_of;
        tcsprotocol::node::physical::provisional::allow_on_this_thread();
        // A battery at 28 V, or at 18 V while its 10 A load is not shed.
        let (world, place) = world_of(
            "components:
  - type battery:
      - component: battery
        capacity: \"100 Ah\"
        charge: \"0.5\"
        empty: \"24 V\"
        full: \"32 V\"
        resistance: \"1 ohm\"
  - type bus:
      - component: bus
  - type load:
      - component: heaters
        current: \"10 A\"
connections:
  - from: heaters.current
    to: bus.demand
  - from: bus.current
    to: battery.offered
",
        );
        let shed = place("heaters.shed");
        world.drive_by_hand(shed, 1.0, Instant::now());
        let port = a_free_port();
        let mut config = config_at(port, false, 20, Faults::default());
        config.depends = Some(Arc::new(Dependence::new(
            world.clone(),
            Some((place("battery.voltage"), 20.0)),
            None,
        )));
        let mut device = SimulatedDevice::new(config);
        device.start().expect("the device starts");

        let mut buf = [0u8; 64];
        let mut handler = connect_to(port);
        handler
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");
        assert_ne!(handler.read(&mut buf).expect("a packet"), 0);

        // Browned out: the link ends, after whatever was on its way.
        world.drive_by_hand(shed, 0.0, Instant::now());
        let deadline = Instant::now() + Duration::from_secs(5);
        while handler.read(&mut buf).expect("packets or the end") != 0 {
            assert!(Instant::now() < deadline, "it never hung up");
        }

        // Off, it takes no connection: the system queues one, and nothing
        // comes over it.
        let mut second = connect_to(port);
        second
            .set_read_timeout(Some(Duration::from_millis(300)))
            .expect("a read timeout");
        assert!(second.read(&mut buf).is_err(), "it sent while browned out");

        // Back on, it takes the waiting connection and sends.
        world.drive_by_hand(shed, 1.0, Instant::now());
        second
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");
        let n = second.read(&mut buf).expect("a packet once it is back");
        assert_ne!(n, 0, "it hung up once it was back");

        device.stop();
    }
}
