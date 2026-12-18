//! The loop a simulated device's thread runs: take what the vehicle sends
//! the moment it arrives, and send a packet of its own when one is due.
//!
//! One loop for every kind of device, whatever carries its bytes: a kind is
//! a [`Link`], which says how to send and receive and what to wait on. The
//! thread sleeps until there is something to do -- a datagram or a
//! connection, the next packet's moment, a change in the physical model it
//! signals, a setting changed in its panel, or a Stop -- and not until it is
//! time to look whether there is. Where nothing says that something has
//! happened, as nothing does when a pty's far end is opened again, it looks:
//! see [`Link::source`].

use std::io;

use rand::rngs::ThreadRng;
use rand::Rng;

use tcsos::sync::Mutex;
use tcsos::time::{Duration, Instant};
use tcsos::wait::{Source, Waitable};

use crate::device::{
    a_packet_from, hangs_up, hung_up, ignore_this_request, lateness,
    send_in_segments, works, DeviceConfig, DeviceStats, Pacing, Produce,
};
use crate::node::physical::{driven, Attachment};
use crate::running::Running;

/// How often a link that cannot be waited on is looked at, for a device
/// with neither a polling interval nor a packet interval to look at it by:
/// a stream that cannot take a connection just now.
const LOOK_EVERY: Duration = Duration::from_millis(10);

/// The most bytes taken from a link at once.
const MOST_BYTES: usize = 4096;

/// What carries a simulated device's bytes: a socket, a pty, a bus.
pub(crate) trait Link {
    /// Says what is ready to read when the vehicle has sent something or
    /// connected.
    ///
    /// # Returns
    ///
    /// What to wait on: [`Source::NONE`] for a link the vehicle can send
    /// nothing over, and `None` for one that has nothing to wait on just
    /// now, or ever, though something can happen to it. That one is looked
    /// at every polling interval instead, or every packet interval where it
    /// has none.
    fn source(&self) -> Option<Source>;

    /// Takes a connection that is waiting, on a link that has them.
    ///
    /// # Arguments
    ///
    /// * `config` - The device's configuration, which says what it needs to
    ///              work.
    /// * `sent`   - How many packets it has sent in all.
    ///
    /// # Returns
    ///
    /// Whether one was taken now.
    fn connect(&mut self, config: &DeviceConfig, sent: u64) -> bool {
        let _ = (config, sent);
        false
    }

    /// Says whether there is anywhere to send a packet.
    ///
    /// # Returns
    ///
    /// Whether there is.
    fn is_up(&self) -> bool {
        true
    }

    /// Reads what the vehicle has sent, without waiting for it.
    ///
    /// # Arguments
    ///
    /// * `into` - Where it goes.
    ///
    /// # Returns
    ///
    /// How many bytes came: nought for nothing.
    fn receive(&mut self, into: &mut [u8]) -> usize {
        let _ = into;
        0
    }

    /// Makes a packet's bytes, before its faults. Random ones, unless the
    /// kind of device says otherwise.
    ///
    /// # Arguments
    ///
    /// * `rng`  - Where random bytes come from.
    /// * `size` - The packet's size.
    ///
    /// # Returns
    ///
    /// The bytes.
    fn generate(&mut self, rng: &mut ThreadRng, size: usize) -> Vec<u8> {
        (0..size).map(|_| rng.gen()).collect()
    }

    /// Says how large a segment the link takes.
    ///
    /// # Arguments
    ///
    /// * `asked` - The size the simulator file gives; nought for a packet
    ///             sent whole.
    ///
    /// # Returns
    ///
    /// The size, which is no more than was asked for.
    fn segment_size(&self, asked: usize) -> usize {
        asked
    }

    /// Sends one segment.
    ///
    /// # Arguments
    ///
    /// * `segment` - Its bytes.
    ///
    /// # Returns
    ///
    /// How many went.
    ///
    /// # Errors
    ///
    /// What the system said where it could not be sent.
    fn send(&mut self, segment: &[u8]) -> io::Result<usize>;

    /// Told once a packet has been sent, or has failed to be.
    fn has_sent(&mut self) {}

    /// Ends the connection, on a link that has them.
    ///
    /// # Returns
    ///
    /// Whether there was one to end.
    fn hang_up(&mut self) -> bool {
        false
    }
}

/// When a device that keeps a pace takes its turns: one at once, and then
/// one every packet interval.
#[derive(Debug, Default)]
pub(crate) struct Turns {
    /// When the last was taken; `None` until one has been.
    last: Option<Instant>,
}

impl Turns {
    /// Takes a turn, if one is due. None ever is for a device that is not
    /// sending or has no packet interval.
    ///
    /// # Arguments
    ///
    /// * `pacing` - The device's pacing, as it is now.
    ///
    /// # Returns
    ///
    /// Whether one was.
    pub(crate) fn take(&mut self, pacing: &Pacing) -> bool {
        // The clock is read after the moment is worked out, and not before:
        // the first is due at the moment it is asked about.
        let due = self.next(pacing).is_some_and(|at| at <= Instant::now());
        if due {
            self.take_early();
        }
        due
    }

    /// Takes a turn now, due or not: the next is a packet interval from
    /// here.
    fn take_early(&mut self) {
        self.last = Some(Instant::now());
    }

    /// Says when the next is due.
    ///
    /// # Arguments
    ///
    /// * `pacing` - The device's pacing, as it is now.
    ///
    /// # Returns
    ///
    /// When; `None` for a device that takes none.
    pub(crate) fn next(&self, pacing: &Pacing) -> Option<Instant> {
        if !pacing.sending || !pacing.produces() {
            return None;
        }
        Some(
            self.last.map_or_else(Instant::now, |last| {
                last + pacing.packet_interval
            }),
        )
    }
}

/// The sooner of two moments, either of which may never come.
///
/// # Arguments
///
/// * `one`   - A moment, or `None` for never.
/// * `other` - Another.
///
/// # Returns
///
/// The sooner; `None` where neither comes.
pub(crate) fn sooner(
    one: Option<Instant>,
    other: Option<Instant>,
) -> Option<Instant> {
    match (one, other) {
        (Some(one), Some(other)) => Some(one.min(other)),
        (one, other) => one.or(other),
    }
}

/// Runs a simulated device over its link until it is stopped.
///
/// A packet goes every packet interval, whether or not anything has been
/// heard from the vehicle; or, from a device that is triggered, for each
/// request and at no other time; or, from one that signals a decision, at
/// once when it changes as well. One the vehicle drives sends nothing, and
/// drives its part of the physical model by what it is sent.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Whether it is to go on: it returns soon after it is
///               stopped.
/// * `stats`   - Where it counts what it sends and receives.
/// * `link`    - What carries its bytes.
pub(crate) fn exchange(
    config: &DeviceConfig,
    running: &Running,
    stats: &Mutex<DeviceStats>,
    link: &mut impl Link,
) {
    let mut rng = rand::thread_rng();
    let mut buf = vec![0u8; MOST_BYTES];
    let mut turns = Turns::default();
    // Packets that have gone, which the faults that are counted rather than
    // random ask about.
    let mut sent = 0u64;
    let is_driven = config.driven
        || config.attachment.as_ref().is_some_and(Attachment::drives);
    let has_changed = |pacing: &Pacing| {
        pacing.sending
            && config
                .attachment
                .as_ref()
                .is_some_and(Attachment::has_changed)
    };

    while running.is_on() {
        let pacing = Pacing::read(config);

        // One that has just been connected to sends at once.
        let mut turn = turns.take(&pacing);
        if link.connect(config, sent) || has_changed(&pacing) {
            turns.take_early();
            turn = true;
        }
        // Noticed now, whatever becomes of the packet that says so: one
        // that is dropped is lost, as any other is.
        if let Some(attachment) = config.attachment.as_ref().filter(|_| turn) {
            attachment.notice();
        }

        // Read first, so that a request is answered in the pass it arrives
        // in. The world is told before the statistics are, so that nothing
        // holds their lock across the world's own.
        let asked = if link.is_up() {
            link.receive(&mut buf)
        } else {
            0
        };
        if asked > 0 {
            driven(&config.attachment, &config.name, &buf[..asked]);
            let mut guard = stats.lock().unwrap();
            guard.a_packet_has_come(&buf[..asked]);
            guard.bytes_recv += asked as u64;
        }

        if link.is_up()
            && !is_driven
            && pacing.a_packet_is_due(config.triggered, asked, turn)
            && !ignore_this_request(config, &mut rng)
        {
            let late = lateness(config, &mut rng);
            let packet =
                match a_packet_from(config, &pacing, sent, &mut rng, |r, n| {
                    link.generate(r, n)
                }) {
                    Produce::Send(packet) => packet,
                    // Dropped, or gone quiet: nothing goes, and nothing is
                    // counted, because nothing moved.
                    Produce::Nothing => Vec::new(),
                };
            // However late this one is being made, before it goes.
            running.wait(late);
            let (bytes, whole) = send_in_segments(
                &packet,
                link.segment_size(pacing.segment_size),
                pacing.segment_interval,
                running,
                &mut |segment| link.send(segment),
            );
            if bytes > 0 {
                let mut guard = stats.lock().unwrap();
                guard.bytes_sent += bytes;
                if whole {
                    guard.a_packet_has_gone(&packet);
                    sent += 1;
                }
            }
            link.has_sent();
        }

        // And hanging up, for a device told to. The vehicle sees the end of
        // its link, and the device listens again, so it can be reconnected
        // to rather than having gone for good.
        if hangs_up(config, sent) && link.hang_up() {
            if config.depends.as_ref().is_some_and(|d| d.was_off()) {
                eprintln!(
                    "{}: hanging up, its power or its temperature out of its \
                     range",
                    config.name
                );
            } else {
                eprintln!("{}: hanging up after {sent} packets", config.name);
            }
            sent = 0;
            hung_up(config);
        }

        // What can have changed while the packet was being sent is read
        // afresh: what woke a wait during it will not wake the next.
        let pacing = Pacing::read(config);
        if has_changed(&pacing) {
            continue;
        }
        let mut until = None;
        if link.is_up() && !is_driven && !config.triggered {
            until = turns.next(&pacing);
        }
        if pacing.sending {
            let change =
                config.attachment.as_ref().and_then(Attachment::next_change);
            until = sooner(until, change);
        }
        let source = link.source().unwrap_or_else(|| {
            let look = match config.polling_interval {
                Some(polled) => polled,
                None if pacing.produces() => pacing.packet_interval,
                None => LOOK_EVERY,
            };
            until = sooner(until, Some(Instant::now() + look));
            Source::NONE
        });
        running.wait_on(source, until);
    }
}

/// What listens for a stream's connections, over TCP or at a path.
pub(crate) trait Listens: Waitable {
    /// A connection of its kind.
    type Stream: io::Read + io::Write + Waitable;

    /// Takes a connection that is waiting, and makes it one whose reads and
    /// writes do not wait.
    ///
    /// # Returns
    ///
    /// The connection.
    ///
    /// # Errors
    ///
    /// `WouldBlock` where none was waiting, and otherwise what the system
    /// said of one it could not give.
    fn take(&self) -> io::Result<Self::Stream>;
}

/// A stream's link: a listener, and the one connection it has at a time.
pub(crate) struct StreamLink<L: Listens> {
    /// What the vehicle connects to.
    listener: L,
    /// The connection, while there is one.
    connection: Option<L::Stream>,
    /// Whether a connection is to be waited for: not while the device is
    /// off, there being no part at its end to answer, nor while one that is
    /// waiting cannot be taken, as with no descriptors left for it.
    taking: bool,
}

impl<L: Listens> StreamLink<L> {
    /// Makes the link of a listener.
    ///
    /// # Arguments
    ///
    /// * `listener` - What the vehicle connects to, whose accept does not
    ///                wait.
    ///
    /// # Returns
    ///
    /// The link, not connected.
    pub(crate) fn new(listener: L) -> Self {
        Self {
            listener,
            connection: None,
            taking: true,
        }
    }
}

impl<L: Listens> Link for StreamLink<L> {
    fn source(&self) -> Option<Source> {
        match &self.connection {
            Some(connection) => Some(connection.source()),
            None if self.taking => Some(self.listener.source()),
            // A connection may be waiting already, and a wait for one would
            // end at once, over and over. Nothing says when the device is
            // back on or a descriptor free, so it is looked at.
            None => None,
        }
    }

    fn connect(&mut self, config: &DeviceConfig, sent: u64) -> bool {
        if self.connection.is_some() {
            return false;
        }
        self.taking = works(config, sent);
        if self.taking {
            match self.listener.take() {
                Ok(connection) => self.connection = Some(connection),
                Err(e) => self.taking = e.kind() == io::ErrorKind::WouldBlock,
            }
        }
        self.connection.is_some()
    }

    fn is_up(&self) -> bool {
        self.connection.is_some()
    }

    fn receive(&mut self, into: &mut [u8]) -> usize {
        use std::io::Read;

        let Some(connection) = &mut self.connection else {
            return 0;
        };
        match connection.read(into) {
            Ok(n) if n > 0 => n,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                0
            }
            // The vehicle has gone: the next connection is waited for.
            _ => {
                self.connection = None;
                0
            }
        }
    }

    fn send(&mut self, segment: &[u8]) -> io::Result<usize> {
        use std::io::Write;

        match &mut self.connection {
            Some(connection) => connection.write(segment),
            None => Err(io::ErrorKind::NotConnected.into()),
        }
    }

    fn hang_up(&mut self) -> bool {
        // Dropping the connection closes it.
        self.connection.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{
        arrives_within, DeviceProtocol, SimulatedDevice, MOST,
    };
    use crate::node::physical::tests::{world_of, zone_world};
    use crate::node::physical::Power;
    use std::io::Read;
    use tcsos::net::{TcpStream, UdpSocket};
    use tcsos::sync::atomic::{AtomicBool, AtomicU32};
    use tcsos::sync::Arc;
    use tcsos::wait::{wait, Ready, Watch};

    /// A device with an hour between its turns, so that what it does within
    /// a test is done because something happened and not because it looked.
    ///
    /// # Arguments
    ///
    /// * `protocol`   - What it is reached over.
    /// * `address`    - Where.
    /// * `port`       - And on what port, for a protocol with ports.
    /// * `attachment` - What it is to the world, if anything.
    ///
    /// # Returns
    ///
    /// Its configuration: twelve-byte packets, sending, not triggered.
    fn unhurried(
        protocol: DeviceProtocol,
        address: &str,
        port: u16,
        attachment: Option<Attachment>,
    ) -> DeviceConfig {
        DeviceConfig {
            depends: None,
            attachment,
            chip: None,
            thermostats: Vec::new(),
            name: "unhurried".to_string(),
            protocol,
            address: address.to_string(),
            port,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered: false,
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(12)),
            packet_interval_ms: Arc::new(AtomicU32::new(3_600_000)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            polling_interval: None,
            evdev: None,
            usb: None,
        }
    }

    /// The vehicle's end of a UDP link, which waits for a device's packets.
    ///
    /// # Returns
    ///
    /// The socket, and its port.
    fn vehicle() -> (UdpSocket, u16) {
        let socket = tcs_testing::bound();
        socket.set_read_timeout(Some(MOST)).expect("a timeout");
        let port = tcs_testing::port(&socket);
        (socket, port)
    }

    /// A part the vehicle drives is driven by what it sends when it arrives,
    /// and not when the device next has a turn.
    #[test]
    fn a_driven_device_takes_a_decision_as_it_arrives() {
        let (world, place) = zone_world();
        let heat = place("heater_1.heat");
        let at = tcs_testing::free();
        let mut device = SimulatedDevice::new(unhurried(
            DeviceProtocol::Udp,
            "127.0.0.1",
            at,
            Some(Attachment::Drives {
                world: world.clone(),
                place: place("heater_1.on"),
                unit: None,
                power: Arc::new(Power::new(true, true)),
                basic: None,
            }),
        ));
        device.start_and_wait();
        let (vehicle, _) = vehicle();
        for (count, on) in [(1, 1u8), (2, 0), (3, 1)] {
            vehicle.send_to(&[on], ("127.0.0.1", at)).expect("sent");
            assert!(device.within(MOST, |stats| stats.packets_recv == count));
            assert_eq!(world.read(heat, Instant::now()) > 0.0, on == 1);
        }
        // And a stop does not wait out the hour either, or this would.
        device.stop();
    }

    /// A device made silent in its panel and then made to send again does
    /// so at once, its turn having come while it was silent.
    #[test]
    fn a_device_enabled_in_its_panel_sends_at_once() {
        let (vehicle, port) = vehicle();
        let config = unhurried(DeviceProtocol::Udp, "127.0.0.1", port, None);
        config
            .sending
            .store(false, tcsos::sync::atomic::Ordering::SeqCst);
        let mut device = SimulatedDevice::new(config);
        device.start_and_wait();
        assert!(
            !arrives_within(&vehicle, Duration::from_millis(50)),
            "it sent while it was silent"
        );
        device.send(true);
        assert!(arrives_within(&vehicle, MOST), "it never sent");
        device.stop();
    }

    /// A device that signals a decision says so when it changes, which here
    /// is when something is driven.
    #[test]
    fn a_signalled_decision_is_said_as_it_changes() {
        let (world, place) = zone_world();
        let (vehicle, port) = vehicle();
        let mut device = SimulatedDevice::new(unhurried(
            DeviceProtocol::Udp,
            "127.0.0.1",
            port,
            Some(Attachment::Signals {
                world: world.clone(),
                place: place("heater_1.heating"),
                said: Default::default(),
                basic: None,
            }),
        ));
        device.start_and_wait();
        let mut said = [0u8; 8];
        let mut hears = || {
            let n = vehicle.recv(&mut said).expect("what it signals");
            said[..n].to_vec()
        };
        assert_eq!(hears(), b"0");
        for (on, says) in [(1.0, b"1"), (0.0, b"0")] {
            world.drive_by_hand(place("heater_1.on"), on, Instant::now());
            assert_eq!(hears(), says);
        }
        device.stop();
    }

    /// Lines pulled to what the world says are said to the vehicle when that
    /// changes.
    #[test]
    fn a_pulled_line_is_said_as_it_changes() {
        let (world, place) = zone_world();
        let at = tcs_testing::free();
        let mut config = unhurried(
            DeviceProtocol::GpioUdp,
            "127.0.0.1",
            at,
            Some(Attachment::Pulls {
                world: world.clone(),
                places: vec![place("heater_1.heating")],
            }),
        );
        config.gpio_lines = vec![3];
        let mut device = SimulatedDevice::new(config);
        device.start_and_wait();
        let (vehicle, _) = vehicle();
        vehicle.send_to(&[], ("127.0.0.1", at)).expect("the hello");
        let mut said = [0u8; 8];
        for (on, says) in [(None, b"0"), (Some(1.0), b"1"), (Some(0.0), b"0")] {
            if let Some(on) = on {
                world.drive_by_hand(place("heater_1.on"), on, Instant::now());
            }
            let n = vehicle.recv(&mut said).expect("what the line is");
            assert_eq!(&said[..n], says);
        }
        device.stop();
    }

    /// A stream whose far end goes away takes the next connection, and
    /// sends on it at once.
    #[test]
    fn a_stream_takes_another_connection_once_the_first_has_gone() {
        let at = tcs_testing::free();
        let mut device = SimulatedDevice::new(unhurried(
            DeviceProtocol::Tcp,
            "127.0.0.1",
            at,
            None,
        ));
        device.start_and_wait();
        for which in ["first", "second", "third"] {
            let mut vehicle =
                TcpStream::connect(("127.0.0.1", at)).expect("it listens");
            assert!(
                arrives_within(&vehicle, MOST),
                "nothing came over the {which} connection"
            );
            let mut packet = [0u8; 64];
            assert_eq!(vehicle.read(&mut packet).expect("a packet"), 12);
        }
        device.stop();
    }

    /// A listener that cannot give the connection that is waiting is looked
    /// at, and not waited on, or the wait would end at once, over and over.
    #[test]
    fn a_connection_that_cannot_be_taken_is_looked_at_and_not_waited_on() {
        use std::cell::Cell;
        use tcsos::net::TcpListener;

        /// A listener whose take says what it is told to.
        struct Says(TcpListener, Cell<io::ErrorKind>);
        impl Waitable for Says {
            fn source(&self) -> Source {
                self.0.source()
            }
        }
        impl Listens for Says {
            type Stream = TcpStream;
            fn take(&self) -> io::Result<TcpStream> {
                Err(self.1.get().into())
            }
        }

        let config = unhurried(DeviceProtocol::Tcp, "127.0.0.1", 0, None);
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let none = io::ErrorKind::WouldBlock;
        let mut link = StreamLink::new(Says(listener, Cell::new(none)));
        for (kind, waited_on) in [
            (none, true),
            (io::ErrorKind::OutOfMemory, false),
            (none, true),
        ] {
            link.listener.1.set(kind);
            assert!(!link.connect(&config, 0));
            assert_eq!(link.source().is_some(), waited_on, "{kind:?}");
        }
    }

    /// A link with nothing to wait on, as an I2C chip's registers have, is
    /// looked at every polling interval, whatever the packet interval is.
    #[test]
    fn a_link_nothing_announces_is_looked_at_every_polling_interval() {
        /// A link that says when it is looked at.
        struct Looked(tcsos::sync::mpsc::Sender<()>);
        impl Link for Looked {
            fn source(&self) -> Option<Source> {
                None
            }
            fn receive(&mut self, _into: &mut [u8]) -> usize {
                let _ = self.0.send(());
                0
            }
            fn send(&mut self, segment: &[u8]) -> io::Result<usize> {
                Ok(segment.len())
            }
        }

        let polled = Duration::from_millis(30);
        let mut config = unhurried(DeviceProtocol::I2c, "", 0, None);
        config.polling_interval = Some(polled);
        let running = Arc::new(Running::new().expect("a wakeup"));
        let (look, looks) = tcsos::sync::mpsc::channel();
        let its = running.clone();
        let started = Instant::now();
        let device = tcsos::thread::spawn(move || {
            exchange(&config, &its, &Default::default(), &mut Looked(look));
        });
        // An hour between its packets, so only the polling interval can
        // have it look again.
        for _ in 0..4 {
            looks.recv_timeout(MOST).expect("it looks again");
        }
        assert!(started.elapsed() >= polled, "it looked too soon");
        running.stop();
        device.join().expect("it stops");
    }

    /// With a pty's far end let go a wait on it would end at once, over and
    /// over, so what is waited on is its being opened again.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_pty_let_go_is_waited_on_until_it_is_opened_again() {
        use crate::pty::SimulatedNode;
        use tcsos::fs::OpenOptions;

        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("line").display().to_string();
        let mut line = SimulatedNode::open("a line", &path).expect("a pty");
        let mut buf = [0u8; 8];
        let ready = |line: &SimulatedNode, most: Duration| {
            let source = line.source().expect("something to wait on");
            let mut set = [Watch::new(source, Ready::READ)];
            wait(&mut set, Some(most)).expect("it can be waited on");
            set[0].got.any()
        };
        let opened = || {
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .expect("the line opens")
        };

        assert_eq!(line.receive(&mut buf), 0);
        assert!(!ready(&line, Duration::ZERO), "not opened yet");
        let far = opened();
        assert_eq!(line.receive(&mut buf), 0);
        assert!(!ready(&line, Duration::ZERO), "opened, with nothing sent");
        drop(far);
        // The first finds it let go, and the second forgets the opening
        // before that.
        assert_eq!(line.receive(&mut buf), 0);
        assert_eq!(line.receive(&mut buf), 0);
        assert!(!ready(&line, Duration::ZERO), "let go, and nothing to do");
        let _far = opened();
        assert!(ready(&line, MOST), "opened again, which ends the wait");
        assert_eq!(line.receive(&mut buf), 0);
        assert!(!ready(&line, Duration::ZERO), "open, and waited on again");
    }

    /// What the world foresees wakes a device that signals it: a lander's
    /// contact with the ground, with nothing else asking the world anything.
    #[test]
    fn a_foreseen_change_is_said_as_it_happens() {
        let (world, place) = world_of(
            "components:
  - type body:
      - component: lander
        altitude: \"0.1 m\"
        gravity: \"1.62 m/s2\"
        mass: \"1500 kg\"
        velocity: \"-1 m/s\"
  - type engine:
      - component: engine
        fuel: \"800 kg\"
        isp: 311 s
        thrust: \"16000 N\"
connections:
  - { from: engine.force, to: lander.force }
  - { from: engine.flow, to: lander.flow }
",
        );
        let (vehicle, port) = vehicle();
        let mut device = SimulatedDevice::new(unhurried(
            DeviceProtocol::Udp,
            "127.0.0.1",
            port,
            Some(Attachment::Signals {
                world,
                place: place("lander.contact"),
                said: Default::default(),
                basic: None,
            }),
        ));
        device.start_and_wait();
        // Whether it was still falling when the device first spoke is the
        // machine's affair; that it lands, and says so, is not.
        let mut said = [0u8; 8];
        loop {
            let n = vehicle.recv(&mut said).expect("what it signals");
            if &said[..n] == b"1" {
                break;
            }
        }
        device.stop();
    }
}
