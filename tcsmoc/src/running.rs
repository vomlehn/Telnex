//! That a ground station's loop, once running, allocates nothing: a beacon
//! pass, a datum from a gateway node, a ping and its answer, and a command
//! sent. A beacon is text, read in place by `tcsprotocol::Beacon::read`, so
//! a beacon pass allocates nothing to unpack it.
//!
//! One test binary has one allocator, so these are together, under the one
//! that counts.

use std::cell::Cell;
use tcsos::net::UdpSocket;
use tcsos::time::Duration;

use tcsprotocol::graph::Graph;
use tcsprotocol::{
    Beacon, Command, ConfigDigest, ConfigVersion, HostPort, PingCommand,
};

use crate::beacon::{Arrived, Beacons, Link, Schedule};
use crate::connection::{Connection, UdpConnection};
use crate::gateway::GatewayReceiver;
use crate::ping::Pinger;

/// The process's allocator, counting what one thread asks of it while that
/// thread says to.
mod counting {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        pub static COUNTING: Cell<bool> = const { Cell::new(false) };
        pub static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    pub struct Counting;

    fn note() {
        if COUNTING.try_with(Cell::get).unwrap_or(false) {
            let _ = COUNT.try_with(|count| count.set(count.get() + 1));
        }
    }

    // SAFETY: GlobalAlloc asks that an allocator not unwind and that it give
    // and take back memory as its layouts say. Every method here hands its
    // arguments unchanged to System, which keeps that contract, and before it
    // only counts: `note` touches two const-initialized thread locals through
    // `try_with`, which neither allocates nor panics, even while the thread
    // is being torn down.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            note();
            System.alloc(layout)
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            note();
            System.alloc_zeroed(layout)
        }
        unsafe fn realloc(
            &self,
            ptr: *mut u8,
            layout: Layout,
            size: usize,
        ) -> *mut u8 {
            note();
            System.realloc(ptr, layout, size)
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            System.dealloc(ptr, layout)
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;
}

/// Counts the allocations `work` makes on this thread.
///
/// # Arguments
///
/// * `work` - What to run while counting.
///
/// # Returns
///
/// How many allocations and reallocations it made.
fn allocations_in(work: impl FnOnce()) -> usize {
    counting::COUNT.with(|count| count.set(0));
    counting::COUNTING.with(|on| on.set(true));
    work();
    counting::COUNTING.with(|on| on.set(false));
    counting::COUNT.with(Cell::get)
}

/// Finds a UDP port on the loopback address that nothing holds.
///
/// # Returns
///
/// The port, free when it was looked at.
///
/// # Panics
///
/// If no port can be bound.
fn a_free_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0")
        .expect("a port")
        .local_addr()
        .expect("its address")
        .port()
}

/// Packing a beacon allocates nothing once the packer is made, as the
/// vehicle's beacon thread packs one every interval: the generated code
/// formats each field into the room its packet holds, and encodes into the
/// buffer the packer made. And reading one allocates nothing either.
#[test]
fn packing_and_reading_a_beacon_allocate_nothing() {
    let mut packer = tcsprotocol::BeaconPacker::new();
    let digest = ConfigDigest([7; 32]);
    let beacon = Beacon::new(
        1,
        ConfigVersion::of_this_build(),
        digest,
        tcsprotocol::graph::link_table::LinkDigest([8; 32]),
    );
    let mut read = None;
    let made = allocations_in(|| {
        for sequence in 1..=50u32 {
            let packed =
                packer.pack(&Beacon { sequence, ..beacon }.restart_flag(true));
            read = Some(Beacon::read(packed));
        }
    });
    assert_eq!(made, 0, "packing and reading allocated {made} times");
    assert_eq!(
        read,
        Some(Ok(Beacon {
            sequence: 50,
            ..beacon
        }
        .restart_flag(true)))
    );
}

/// Once the first has been heard, a beacon pass allocates nothing: not to
/// unpack the beacon, which `tcsprotocol::Beacon::read` reads in place, not
/// for what the beacon said, and not for the pass it hands back.
#[test]
fn a_beacon_pass_allocates_nothing() {
    let vehicle = UdpSocket::bind("127.0.0.1:0").expect("the vehicle's socket");
    let from = vehicle.local_addr().expect("its address");
    let port = a_free_port();
    let link = Link {
        send: HostPort {
            address: "127.0.0.1".to_string(),
            port: from.port(),
        },
        recv: HostPort {
            address: "127.0.0.1".to_string(),
            port,
        },
    };
    let digest = ConfigDigest([7; 32]);
    let Ok(mut beacons) =
        Beacons::listening(link, Schedule::standard(), Some(digest))
    else {
        // The port was taken between being chosen and being bound.
        return;
    };
    let beacon = |sequence: u32| {
        Beacon::new(
            sequence,
            ConfigVersion::of_this_build(),
            digest,
            tcsprotocol::graph::link_table::LinkDigest([8; 32]),
        )
        .to_bytes()
    };
    let datagrams: Vec<Vec<u8>> = (1..=23).map(beacon).collect();

    // Where to, worked out once: a name and a port is looked up each time
    // it is sent to, which allocates.
    let to = tcsos::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut sequence = datagrams.iter();
    let mut heard = |beacons: &mut Beacons| {
        let datagram = sequence.next().expect("a beacon to send");
        vehicle.send_to(datagram, to).expect("sent");
        let pass = beacons.pass();
        assert_eq!(pass.arrived, Arrived::Beacon);
        assert!(pass.remarks.is_empty(), "{:?}", pass.remarks);
        assert!(pass.said.starts_with("tcspecial v"), "{}", pass.said);
    };
    for _ in 0..3 {
        heard(&mut beacons);
    }
    let made = allocations_in(|| {
        for _ in 0..20 {
            heard(&mut beacons);
        }
    });
    assert_eq!(made, 0, "twenty beacon passes allocated {made} times");
}

/// A datum received into a buffer made beforehand allocates nothing.
#[test]
fn a_datum_received_into_a_buffer_allocates_nothing() {
    let port = a_free_port();
    let dir = tempfile::tempdir().expect("a directory");
    let path = dir.path().join("vehicle.ytcs");
    tcsos::fs::write(
        &path,
        format!(
            "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:{}\"
        world-in: [a]
devices:
  - type network:
      - device: a
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out: [ground.a]
",
            port
        ),
    )
    .expect("written");
    let graph = Graph::load(&path).expect("it reads");
    let Ok(mut gateway) = GatewayReceiver::open(&graph, "ground") else {
        return;
    };
    let vehicle = UdpSocket::bind("127.0.0.1:0").expect("the vehicle's socket");
    let mut buffer = vec![0u8; gateway.datum_bytes()];
    let to = tcsos::net::SocketAddr::from(([127, 0, 0, 1], port));

    // As tcspecial sends an untyped source's bytes: after their count.
    let datagram = b"\x06293.15";
    let mut round = |gateway: &mut GatewayReceiver| {
        vehicle.send_to(datagram, to).expect("sent");
        let arrival = gateway
            .receive_into(Some(Duration::from_secs(5)), &mut buffer)
            .expect("it reads")
            .expect("it arrives");
        assert_eq!(gateway.source(arrival.source), Some("a"));
        assert_eq!(&buffer[..arrival.length], b"293.15");
    };
    round(&mut gateway);
    let made = allocations_in(|| {
        for _ in 0..20 {
            round(&mut gateway);
        }
    });
    assert_eq!(made, 0, "twenty data allocated {made} times");
}

/// A datum longer than the buffer is refused, not cut short.
#[test]
fn a_datum_longer_than_the_buffer_is_refused() {
    let port = a_free_port();
    let dir = tempfile::tempdir().expect("a directory");
    let path = dir.path().join("vehicle.ytcs");
    tcsos::fs::write(
        &path,
        format!(
            "gateways:
  - type gateway_radio:
      - gateway: ground
        ground_base: \"127.0.0.1:{}\"
        world-in: [a]
devices:
  - type network:
      - device: a
        address: \"127.0.0.1:7001\"
        protocol: udp
        world-out: [ground.a]
",
            port
        ),
    )
    .expect("written");
    let graph = Graph::load(&path).expect("it reads");
    let Ok(mut gateway) = GatewayReceiver::open(&graph, "ground") else {
        return;
    };
    let vehicle = UdpSocket::bind("127.0.0.1:0").expect("the vehicle's socket");
    vehicle
        .send_to(b"\x06293.15", ("127.0.0.1", port))
        .expect("sent");
    let mut small = [0u8; 3];
    let why = gateway
        .receive_into(Some(Duration::from_secs(5)), &mut small)
        .expect_err("seven bytes do not fit in three");
    assert!(why.contains("sent 7 bytes"), "{why}");
}

/// Pinging, and folding in the answer, allocate nothing once the first of
/// each has been made.
#[test]
fn pinging_allocates_nothing() {
    let mut pinger = Pinger::new();
    let mut answer = [0u8; tcsprotocol::node::vehicle::ping::REPLY_BYTES];
    let mut at = Duration::new(1_760_900_000, 0);

    let mut round = |pinger: &mut Pinger| {
        at += Duration::from_millis(1);
        let sent = pinger.ping(at).expect("a ping");
        let reply =
            tcsprotocol::node::vehicle::ping::reply(sent.as_bytes(), at)
                .expect("answered");
        let length = reply.as_bytes().len();
        answer[..length].copy_from_slice(reply.as_bytes());
        pinger.answered(&answer[..length], at + Duration::from_millis(1));
        assert_eq!(pinger.exchange().round_trip(), Some(1_000_000));
    };
    // From the first ping: the pinger's room is made with it, and twenty
    // takes the count from one digit to two.
    let made = allocations_in(|| {
        for _ in 0..20 {
            round(&mut pinger);
        }
    });
    assert_eq!(made, 0, "twenty pings allocated {made} times");
}

/// Sending a command allocates nothing once the first has been sent.
#[test]
fn sending_a_command_allocates_nothing() {
    let vehicle = UdpSocket::bind("127.0.0.1:0").expect("the vehicle's socket");
    let at = vehicle.local_addr().expect("its address");
    let mut link = UdpConnection::new("127.0.0.1:0", &at.to_string())
        .expect("a connection");
    let command = Command::Ping(PingCommand::new(1));
    let mut taken = [0u8; 1024];

    let mut round = |link: &mut UdpConnection| {
        link.send(&command).expect("sent");
        vehicle.recv(&mut taken).expect("it arrives");
    };
    round(&mut link);
    let made = allocations_in(|| {
        for _ in 0..20 {
            round(&mut link);
        }
    });
    assert_eq!(made, 0, "twenty commands allocated {made} times");
}
