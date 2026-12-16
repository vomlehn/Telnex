/*
 * Implements the beaconing function
 *
 * Why not just sleep in a loop? Because I want to be able to wake up when the
 * interval changes and send a beacon immediately. This is pretty close to
 * the behavior of the Toyota Camry intermittent wiper functionality.
 *
 * NOTE: Once started, it is not possible to turn beaconing off. Still, setting
 * the interval to a very large interval will effectively do so.
 */

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use tcsos::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use tcsos::time::{Duration, SystemTime};

use log::{error, info, trace};
use tcsprotocol::{
    Beacon, BeaconPacker, ConfigDigest, ConfigVersion, TcsResult,
};

use tcsprotocol::beacon::FlightCheck;
use tcsprotocol::graph::link_table::LinkDigest;

use crate::flight_checks::Checked;
use crate::runtime::bus::Publisher;
use crate::runtime::matched::Matched;
use crate::telemetry_log::TelemetryLog;

/// How often beacons go: normally, and across a restart.
///
/// Both from the configuration's `beacon` section. See "The beacon across a
/// restart" in `docs/tcspecial-design.rst`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeaconTiming {
    /// `beacon.default_interval`: once the MOC has connected.
    pub default_interval: Duration,
    /// `beacon.reset_interval`: from a restart's being initiated, and
    /// from every start until the MOC connects.
    pub reset_interval: Duration,
}

#[derive(Clone)]
pub struct BeaconSend {
    pair: ArcCondPair<SystemTime>,
    /// How long until the next beacon: `reset_interval` as the process
    /// starts and once a restart is initiated, `default_interval` once the
    /// MOC connects. Nothing else sets it: the intervals are the
    /// configuration's alone, so every station reading the same
    /// configuration knows them.
    interval: Arc<Mutex<Duration>>,
    timing: BeaconTiming,
    /// Whether the beacons are still going every `reset_interval` because
    /// no CONNECT has come from the MOC since this process started. Shared,
    /// so that the command interpreter's copy clears it for all of them.
    awaiting_connect: Arc<AtomicBool>,
    /// Whether the ground has matched this start, which the restart flag
    /// every beacon carries is the opposite of: set at every start and from
    /// a RESTART being taken, clear once a matching CONNECT has been taken.
    /// Asked without a lock, as each beacon is packed. A RESTART having been
    /// taken also keeps the beacons fast until the process ends: see
    /// [`BeaconSend::restart_initiated`].
    matched: Matched,
    /// Where beacons go, for saying so: `beacon_recv`, which is what tcs-moc
    /// makes its receiving socket out of, or the message ID they are
    /// published under on a software bus.
    dest_addr: String,
    /// Where they come from: `beacon_send`, which is what the socket below is
    /// bound to, so every beacon this sends leaves from there.
    ///
    /// Stated rather than left to the system, and that is the whole of what
    /// replaced multicast: a beacon goes from one named place to one other, so
    /// both are written down, and a firewall rule or a capture filter can
    /// describe the link. Before this it was a multicast group and the name of
    /// a local interface to join it on -- which bought any number of ground
    /// stations and cost an attribute whose being wrong lost every beacon in
    /// silence. On a software bus, the SBN peer they go through.
    from_addr: String,
    /// The telemetry log every beacon is recorded in, shared with the
    /// command interpreter so that one log holds all of the telemetry.
    log: TelemetryLog,
    /// How many beacons this process has sent.
    ///
    /// Shared with every duplicate of this sender, because the thread that
    /// sends them holds one: two counters would both say "the third beacon"
    /// about different beacons.
    sent: Arc<AtomicU32>,
    /// Which beacon the thread that sends them last finished with, sent or
    /// failed, and whether that thread has ended: what
    /// [`BeaconSend::restart_initiated`] waits on, so that a restart goes
    /// ahead only once a beacon carrying its flag has gone.
    finished: Arc<Finished>,
    /// What this build is, the digest of the configuration it read and the
    /// link digest of what it worked out of it, carried in every beacon.
    ///
    /// Settled once, here, rather than read when a beacon goes out: the
    /// digest is of the file this process read, and a file edited since would
    /// otherwise have the beacons claiming a configuration nothing is
    /// serving.
    version: ConfigVersion,
    digest: ConfigDigest,
    links: LinkDigest,
    /// What the checks that no test code is flying found, carried in every
    /// beacon: settled before the first beacon, since a sender cannot be
    /// made without them. See `crate::flight_checks`.
    flight_check: FlightCheck,
    /// What beacons go out of, until [`BeaconSend::start`] hands it to the
    /// thread that sends them: made and bound with the sender, so that
    /// everything that could stop beacons for good is found as the vehicle
    /// opens, but not sending until the vehicle can be commanded.
    unstarted: Arc<Mutex<Option<Out>>>,
}

impl BeaconSend {
    /// Binds where beacons come from and finds where they go, ready for
    /// [`BeaconSend::start`].
    ///
    /// The socket is bound and the destination resolved here, on the caller's
    /// thread, and not on the thread that sends: a `beacon.send` some other
    /// program holds, or a `beacon.recv` that names no address, is then a
    /// vehicle that will not start, said to whoever started it. Found on the
    /// thread, it was a thread that ended in silence and a vehicle that flew
    /// on without beacons -- which the ground cannot tell from a dead one.
    ///
    /// An interval of nought sends none, and is `Ok(None)`.
    ///
    /// The first beacon goes at once, and the next every
    /// `reset_interval` until [`BeaconSend::connected`] is called: every
    /// start is a restart as far as the ground can tell, and is beaconed as
    /// one.
    ///
    /// # Arguments
    ///
    /// * `timing`    - How often beacons go, normally and across a restart.
    /// * `from_addr` - `beacon.send`, where beacons are sent from.
    /// * `dest_addr` - `beacon.recv`, where they go.
    /// * `apid`      - `beacon.apid`, the APID every beacon carries as CCSDS
    ///                 telemetry where the gateway is Yamcs; `None` where
    ///                 beacons carry no header.
    /// * `log`       - The telemetry log every beacon is recorded in.
    /// * `version`   - What this build is, carried in every beacon.
    /// * `digest`    - The digest of the configuration read, carried in every
    ///                 beacon.
    /// * `links`     - The link digest of what was worked out of it,
    ///                 carried in every beacon.
    /// * `checked`   - That every check for test code has been made, and
    ///                 what they found, carried in every beacon.
    /// * `matched`   - Whether the ground has matched this start, which the
    ///                 restart flag in every beacon says the opposite of.
    ///
    /// # Returns
    ///
    /// The sender, whose thread is already sending; `None` where
    /// `timing.default_interval` is nought.
    ///
    /// # Errors
    ///
    /// `TcsError::Config`, naming the setting to change, where `from_addr`
    /// cannot be bound, `dest_addr` does not resolve to an address or `apid`
    /// is not an APID.
    //
    // Ten, each a different thing the sender is made of, as `sending`
    // has: a structure holding them would only be these arguments again.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        timing: BeaconTiming,
        from_addr: tcsprotocol::HostPort,
        dest_addr: tcsprotocol::HostPort,
        apid: Option<u16>,
        log: TelemetryLog,
        version: ConfigVersion,
        digest: ConfigDigest,
        links: LinkDigest,
        checked: Checked,
        matched: Matched,
    ) -> TcsResult<Option<BeaconSend>> {
        if timing.default_interval == Duration::from_secs(0) {
            return Ok(None);
        }

        // Bound where the configuration says beacons come from, port and all.
        // A port the system chose would work -- the datagram carries its
        // source, so the ground could answer it -- and would leave the link
        // describable from one end only: nothing could be filtered, captured
        // or firewalled by a rule somebody could write down beforehand.
        let socket = UdpSocket::bind(from_addr.to_string()).map_err(|e| {
            tcsprotocol::TcsError::Config(format!(
                "beacons cannot be sent from {from_addr} ({e}): change \
                 beacon.send in the configuration's tcspecial section to an \
                 address this machine has and a port nothing else is using"
            ))
        })?;

        // Where they go, resolved once, before the loop: so that sending a
        // beacon allocates nothing. Resolving a name is a lookup that
        // allocates, and the destination does not move.
        let unresolved = || {
            tcsprotocol::TcsError::Config(format!(
                "beacons cannot be sent to {dest_addr}, which does not resolve \
                 to an address: change beacon.recv in the configuration's \
                 tcspecial section to the address the ground listens for \
                 beacons on"
            ))
        };
        let dest: SocketAddr = (dest_addr.address.as_str(), dest_addr.port)
            .to_socket_addrs()
            .map_err(|_| unresolved())?
            .next()
            .ok_or_else(unresolved)?;

        // The header's sender and the room each framed beacon is made in,
        // made here so that sending one allocates nothing.
        let framing = apid
            .map(|apid| {
                tcsprotocol::ccsds::Sender::new(
                    tcsprotocol::ccsds::PacketType::Telemetry,
                    apid,
                )
                .map(|sender| Framing {
                    sender,
                    room: vec![
                        0u8;
                        tcsprotocol::ccsds::HEADER_BYTES
                            + tcsprotocol::BEACON_BYTES
                    ],
                })
                .map_err(|fault| {
                    tcsprotocol::TcsError::Config(format!(
                        "beacon.apid: {fault}"
                    ))
                })
            })
            .transpose()?;

        Ok(Some(BeaconSend::sending(
            timing,
            Out::Socket {
                socket,
                dest,
                framing,
            },
            from_addr.to_string(),
            dest_addr.to_string(),
            log,
            version,
            digest,
            links,
            checked,
            matched,
        )))
    }

    /// Starts sending beacons on a cFS software bus, published under
    /// `beacon.tlm_msgid`, as [`BeaconSend::new`] sends them over UDP.
    ///
    /// # Arguments
    ///
    /// * `timing`    - How often beacons go, normally and across a restart.
    /// * `publisher` - What they are published with, made for them.
    /// * `msgid`     - The message ID they are published under.
    /// * `log`       - The telemetry log every beacon is recorded in.
    /// * `version`   - What this build is, carried in every beacon.
    /// * `digest`    - The digest of the configuration read.
    /// * `links`     - The link digest of what was worked out of it.
    /// * `checked`   - That every check for test code has been made.
    /// * `matched`   - Whether the ground has matched this start.
    ///
    /// # Returns
    ///
    /// The sender, whose thread is already sending; `None` where
    /// `timing.default_interval` is nought.
    //
    // Nine, each a different thing the sender is made of, as `new` has: a
    // structure holding them would only be these arguments again.
    #[allow(clippy::too_many_arguments)]
    pub fn on_bus(
        timing: BeaconTiming,
        publisher: Publisher,
        msgid: u16,
        log: TelemetryLog,
        version: ConfigVersion,
        digest: ConfigDigest,
        links: LinkDigest,
        checked: Checked,
        matched: Matched,
    ) -> Option<BeaconSend> {
        if timing.default_interval == Duration::from_secs(0) {
            return None;
        }
        Some(BeaconSend::sending(
            timing,
            Out::Bus { publisher, msgid },
            "the SBN peer".to_string(),
            format!("message ID {msgid:#06x}"),
            log,
            version,
            digest,
            links,
            checked,
            matched,
        ))
    }

    /// Makes the sender, holding `out` until [`BeaconSend::start`].
    ///
    /// # Arguments
    ///
    /// * `timing`    - How often beacons go, normally and across a restart.
    /// * `out`       - What they go out of: a socket, or the bus.
    /// * `from_addr` - Where they come from, for saying so in the log.
    /// * `dest_addr` - Where they go, for saying so in the log.
    /// * `log`       - The telemetry log every beacon is recorded in.
    /// * `version`   - What this build is, carried in every beacon.
    /// * `digest`    - The digest of the configuration read.
    /// * `links`     - The link digest of what was worked out of it.
    /// * `checked`   - That every check for test code has been made.
    /// * `matched`   - Whether the ground has matched this start.
    ///
    /// # Returns
    ///
    /// The sender, which sends nothing until it is started.
    //
    // Ten, each a different thing the sender is made of: a structure
    // holding them would only be these arguments again.
    #[allow(clippy::too_many_arguments)]
    fn sending(
        timing: BeaconTiming,
        out: Out,
        from_addr: String,
        dest_addr: String,
        log: TelemetryLog,
        version: ConfigVersion,
        digest: ConfigDigest,
        links: LinkDigest,
        checked: Checked,
        matched: Matched,
    ) -> BeaconSend {
        let interval = timing.reset_interval;
        let expiration_time = SystemTime::now() + interval;
        let pair = Arc::new(CondPair {
            lock: Mutex::new(expiration_time),
            cvar: Condvar::new(),
        });

        BeaconSend {
            sent: Arc::new(AtomicU32::new(0)),
            finished: Arc::new(Finished {
                lock: Mutex::new(Done {
                    sequence: 0,
                    ended: false,
                }),
                cvar: Condvar::new(),
            }),
            pair,
            interval: Arc::new(Mutex::new(interval)),
            timing,
            awaiting_connect: Arc::new(AtomicBool::new(true)),
            matched,
            dest_addr,
            from_addr,
            log,
            version,
            digest,
            links,
            flight_check: checked.found(),
            unstarted: Arc::new(Mutex::new(Some(out))),
        }
    }

    /// Starts the thread that sends: the first beacon at once, then one at
    /// the restart interval until a matching CONNECT is taken.
    ///
    /// Called once the vehicle can be commanded, never before: a beacon
    /// tells the ground the vehicle is up, and a ground that answers the
    /// first one with a CONNECT must find the command link open, or the
    /// CONNECT is lost. A second call does nothing.
    ///
    /// # Panics
    ///
    /// If the thread cannot be started, which is the system refusing a
    /// thread at startup.
    pub fn start(&self) {
        let out = match self.unstarted.lock() {
            Ok(mut unstarted) => unstarted.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        let Some(out) = out else {
            return;
        };
        let sender = self.clone();
        // What each beacon is packed with, buffer and all, made once, and
        // here rather than in the thread: see
        // [`crate::runtime::thread::spawn`].
        let packer = BeaconPacker::new();
        crate::runtime::thread::spawn_or_end(
            tcsprotocol::ThreadRole::Beacons,
            tcsprotocol::NO_NODE,
            "beacons",
            move || sender.beacon_send(out, packer),
        );
    }

    /// Sends a beacon now, and then one every interval, for as long as the
    /// process runs.
    ///
    /// Nothing here can end it: everything that could stop beacons for good
    /// was found by `new`. A send that fails -- a route gone, a buffer full --
    /// is said once, when the beacons stop going, and once when they go again,
    /// rather than every interval: a vehicle that cannot reach the ground for
    /// an hour should leave a log that says so in two lines.
    ///
    /// # Arguments
    ///
    /// * `out`    - What beacons go out of.
    /// * `packer` - What each beacon is packed with.
    fn beacon_send(&self, mut out: Out, mut packer: BeaconPacker) {
        // Says the thread has ended when it does, by a panic too, so that a
        // restart waiting for its beacon is not left waiting for ever.
        let _ending = Ending(&self.finished);
        let mut failing = Failing::default();

        let outcome = self.send_beacon(&mut out, &mut packer);
        failing.after(outcome, &self.from_addr, &self.dest_addr);

        loop {
            let mut expiration = self.pair.lock.lock().unwrap();

            // Wait until expiration time or until notified
            while *expiration > SystemTime::now() {
                let timeout = expiration
                    .duration_since(SystemTime::now())
                    .unwrap_or(Duration::from_millis(1));

                let (guard, result) =
                    self.pair.cvar.wait_timeout(expiration, timeout).unwrap();
                expiration = guard;

                if result.timed_out() {
                    break;
                }
            }

            let outcome = self.send_beacon(&mut out, &mut packer);
            failing.after(outcome, &self.from_addr, &self.dest_addr);

            // Calculate next expiration time
            let interval = *self.interval.lock().unwrap();
            let now = SystemTime::now();
            *expiration = now + interval;
        }
    }

    /// Sends the next beacon out of `out`, recording it in the telemetry log
    /// first.
    ///
    /// # Arguments
    ///
    /// * `out`    - What the beacon goes out of.
    /// * `packer` - What it is packed with, which is the thread's own and is
    ///              reused.
    ///
    /// # Returns
    ///
    /// Nothing, once the beacon is sent.
    ///
    /// # Errors
    ///
    /// `TcsError::Io` where the send fails.
    fn send_beacon(
        &self,
        out: &mut Out,
        packer: &mut BeaconPacker,
    ) -> TcsResult<()> {
        let mut sequence = 0;
        let outcome = self.pack_and_send(out, packer, &mut sequence);
        self.finished.with(sequence);
        outcome
    }

    /// Packs the next beacon and sends it out of `out`, as
    /// [`BeaconSend::send_beacon`] says.
    ///
    /// # Arguments
    ///
    /// * `out`      - What the beacon goes out of.
    /// * `packer`   - What it is packed with.
    /// * `sequence` - Set to the beacon's number as soon as it has one, so
    ///                that a send that fails still finishes that beacon.
    ///
    /// # Returns
    ///
    /// Nothing, once the beacon is sent.
    ///
    /// # Errors
    ///
    /// `TcsError::Io` where the send fails.
    fn pack_and_send(
        &self,
        out: &mut Out,
        packer: &mut BeaconPacker,
        sequence: &mut u32,
    ) -> TcsResult<()> {
        // From one: the first beacon is the first beacon, and nought is what
        // every beacon used to carry.
        // SeqCst, as the restart flag is read and set: a beacon numbered
        // after the one a restart saw last was packed after its flag was
        // set. See `BeaconSend::restart_initiated`.
        let this = self.sent.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        *sequence = this;
        let beacon = Beacon::new(this, self.version, self.digest, self.links)
            .restart_flag(!self.matched.is_matched())
            .flight_check(self.flight_check)
            .memory_locked(crate::runtime::vehicle_status::memory_locked())
            .ask_status(crate::runtime::vehicle_status::now().any_error());
        let data = packer.pack(&beacon);
        trace!("send_beacon: sending to {}", self.dest_addr);
        // Recorded before it is sent, as a command response is, so that a
        // beacon the send fails on is still known to have been produced.
        self.log.record(data);
        match out {
            Out::Socket {
                socket,
                dest,
                framing: None,
            } => {
                socket.send_to(data, *dest)?;
            }
            // Under Yamcs, as CCSDS telemetry under beacon.apid.
            Out::Socket {
                socket,
                dest,
                framing: Some(Framing { sender, room }),
            } => {
                let packet = sender.frame(room, data).map_err(|fault| {
                    tcsprotocol::TcsError::Config(format!("a beacon: {fault}"))
                })?;
                socket.send_to(packet, *dest)?;
            }
            // Not sent, and not a failure, where the peer is not connected
            // or has not subscribed: SBN sends a peer only what it asked for.
            Out::Bus { publisher, msgid } => {
                publisher
                    .publish(*msgid, data)
                    .map_err(tcsprotocol::TcsError::Config)?;
            }
        }
        Ok(())
    }

    /// A CONNECT matching the running configuration has been taken from the
    /// MOC, and [`Matched::connected`] has cleared the restart flag: the
    /// beacons go back to their normal interval, starting with one at once
    /// so that the ground sees the flag clear.
    ///
    /// Not once a restart has been initiated: from then until the process
    /// ends, the beacons are the ground's news of the restart, and they stay
    /// fast, with the flag set.
    pub fn connected(&self) {
        if self.matched.is_ending() {
            return;
        }
        let normal = self.timing.default_interval;
        if self.awaiting_connect.swap(false, Ordering::SeqCst) {
            // The one allocation this makes in the command loop, where the
            // log formats the line: once a start, at the first CONNECT, and
            // worth it for the record of when the ground connected.
            info!("the MOC has connected: beacons every {normal:?}");
        }
        self.retime(normal);
    }

    /// A restart has been initiated, and [`Matched::restart_taken`] has set
    /// the restart flag: one beacon goes at once, and the rest every
    /// `reset_interval` until the process ends. They come fast, because the
    /// ground is waiting for the first one of the start that comes back.
    ///
    /// Returns once that first beacon has gone, or its sending failed:
    /// the caller replaces the process next, and a restart that went ahead
    /// at once left the beacon to a thread that might not have run, so that
    /// none carried the flag. Waits for the thread that sends them, which
    /// says when it has finished each beacon, and never on a clock; not at
    /// all where that thread is not running, or has ended.
    pub fn restart_initiated(&self) {
        // Every beacon numbered after this one is packed after the flag was
        // set, the flag being set before this is called.
        let seen = self.sent.load(Ordering::SeqCst);
        self.retime(self.timing.reset_interval);
        let started = match self.unstarted.lock() {
            Ok(unstarted) => unstarted.is_none(),
            Err(poisoned) => poisoned.into_inner().is_none(),
        };
        if started {
            self.finished.after(seen);
        }
    }

    /// Beacons every `interval` from now on, starting with one now.
    fn retime(&self, interval: Duration) {
        // Update the interval
        *self.interval.lock().unwrap() = interval;

        // Set expiration to now to trigger immediate beacon
        *self.pair.lock.lock().unwrap() = SystemTime::now();

        // Wake the worker thread
        self.pair.cvar.notify_one();
    }
}

/// What beacons go out of.
enum Out {
    /// A UDP socket bound to `beacon.send`, sending to `beacon.recv`, and
    /// how each beacon is framed where the gateway is Yamcs.
    Socket {
        socket: UdpSocket,
        dest: SocketAddr,
        framing: Option<Framing>,
    },
    /// A cFS software bus, under `beacon.tlm_msgid`.
    Bus { publisher: Publisher, msgid: u16 },
}

/// How a beacon goes as a CCSDS Space Packet: see [`tcsprotocol::ccsds`].
struct Framing {
    /// The APID, the type and the beacons' own sequence count.
    sender: tcsprotocol::ccsds::Sender,
    /// Where each packet is made: a header and the longest beacon.
    room: Vec<u8>,
}

/// Which beacon the thread that sends them last finished with, and
/// whether it has ended, with what wakes a thread waiting on either.
struct Finished {
    /// What has happened, under the lock the condition variable needs.
    lock: Mutex<Done>,
    /// Woken at every beacon finished, and as the thread ends.
    cvar: Condvar,
}

/// What [`Finished`] holds.
struct Done {
    /// The number of the last beacon finished, sent or failed: 0 before
    /// the first.
    sequence: u32,
    /// Whether the thread that sends beacons has ended, which it does only
    /// by a panic.
    ended: bool,
}

impl Finished {
    /// Says beacon `sequence` is finished, waking whoever waits.
    ///
    /// # Arguments
    ///
    /// * `sequence` - The beacon's number.
    fn with(&self, sequence: u32) {
        let mut done = match self.lock.lock() {
            Ok(done) => done,
            Err(poisoned) => poisoned.into_inner(),
        };
        done.sequence = sequence;
        self.cvar.notify_all();
    }

    /// Waits until a beacon numbered after `seen` is finished, or the
    /// thread that sends them has ended.
    ///
    /// # Arguments
    ///
    /// * `seen` - The number of the last beacon packed before the wait.
    fn after(&self, seen: u32) {
        let mut done = match self.lock.lock() {
            Ok(done) => done,
            Err(poisoned) => poisoned.into_inner(),
        };
        // Compared as a distance, so that the numbers wrapping round after
        // four thousand million beacons changes nothing.
        while !done.ended && (done.sequence.wrapping_sub(seen) as i32) <= 0 {
            done = match self.cvar.wait(done) {
                Ok(done) => done,
                Err(poisoned) => poisoned.into_inner(),
            };
        }
    }
}

/// Says, as it is dropped, that the thread sending beacons has ended:
/// held by that thread for as long as it runs.
struct Ending<'a>(&'a Finished);

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        let mut done = match self.0.lock.lock() {
            Ok(done) => done,
            Err(poisoned) => poisoned.into_inner(),
        };
        done.ended = true;
        self.0.cvar.notify_all();
    }
}

type ArcCondPair<T> = Arc<CondPair<T>>;

struct CondPair<T> {
    lock: Mutex<T>,
    cvar: Condvar,
}

/// How many beacons in a row have failed to go, so that a run of failures is
/// reported when it starts and when it ends, and not at every beacon.
#[derive(Default)]
struct Failing {
    since: u32,
}

impl Failing {
    /// Takes account of one beacon's send, saying what has changed: the
    /// first failure of a run, and the first success after one.
    ///
    /// # Arguments
    ///
    /// * `outcome` - How the send went.
    /// * `from`    - Where beacons are sent from, for saying so.
    /// * `to`      - Where they go, for saying so.
    fn after(&mut self, outcome: TcsResult<()>, from: &str, to: &str) {
        match outcome {
            Ok(()) => {
                if self.since > 0 {
                    info!(
                        "beacons are going from {from} to {to} again, after {} \
                         that could not be sent",
                        self.since
                    );
                }
                self.since = 0;
            }
            Err(e) => {
                if self.since == 0 {
                    error!(
                        "a beacon could not be sent from {from} to {to} ({e}); \
                         this is said again only when one is"
                    );
                }
                self.since = self.since.saturating_add(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use tcsprotocol::CIConfig;

    /// Makes a timing that beacons every fifty milliseconds, across a
    /// restart or not.
    ///
    /// # Returns
    ///
    /// The timing.
    fn fifty() -> BeaconTiming {
        BeaconTiming {
            default_interval: Duration::from_millis(50),
            reset_interval: Duration::from_millis(50),
        }
    }

    /// Every beacon carries the next number, from one.
    ///
    /// Through the thread that really sends them, because the counting is
    /// what is being tested and the sender holds the counter: a test that
    /// called the send twice on one BeaconSend would not say that the beacons
    /// a running spacecraft emits are numbered in order.
    ///
    /// Sent from one stated address to another, which is what beacons are
    /// now: the ground socket is bound first so that its port can be given to
    /// the sender as the place to send to, and the sender's own end is a
    /// loopback port the system chooses, because a test that named one would
    /// fail whenever something else on the machine held it.
    #[test]
    fn the_beacons_are_numbered_in_order_from_one() {
        let ground = tcsos::net::UdpSocket::bind("127.0.0.1:0")
            .expect("a ground socket");
        ground
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a timeout");
        let at = ground.local_addr().expect("where it is");

        let log = TelemetryLog::open(
            &CIConfig {
                links: tcsprotocol::Links::Sockets(tcsprotocol::Sockets {
                    address: "127.0.0.1".to_string(),
                    port: 0,
                    device_command_source_base: tcsprotocol::HostPort {
                        address: "127.0.0.1".to_string(),
                        port: 0,
                    },
                    device_command_dest_base: tcsprotocol::HostPort {
                        address: "127.0.0.1".to_string(),
                        port: 0,
                    },
                    moc_cmd_send: tcsprotocol::HostPort {
                        address: "127.0.0.1".to_string(),
                        port: 4100,
                    },
                    device_source_base: tcsprotocol::HostPort {
                        address: "0.0.0.0".to_string(),
                        port: 6000,
                    },
                    device_dest_base: tcsprotocol::HostPort {
                        address: "127.0.0.1".to_string(),
                        port: 6100,
                    },
                    beacon_send: tcsprotocol::HostPort {
                        address: "127.0.0.1".to_string(),
                        port: 0,
                    },
                    beacon_recv: tcsprotocol::HostPort {
                        address: at.ip().to_string(),
                        port: at.port(),
                    },
                    framing: None,
                }),
                beacon_interval: Duration::from_millis(50),
                reset_interval: Duration::from_millis(50),
                // Nothing to write: what is being tested is what goes out.
                log_dir: None,
                log_segment_bytes: 65_536,
                restart_arm_valid: tcsprotocol::RESTART_ARM_VALID_DEFAULT,
                gateway: tcsprotocol::gateway::GatewayKind::Radio,
                interface: tcsprotocol::InterfaceDigest::of_this_build(),
                configurations: None,
                configurations_kept: tcsprotocol::CONFIGURATIONS_KEPT_DEFAULT,
                load_trials: tcsprotocol::LOAD_TRIALS_DEFAULT,
                thread_stack: tcsprotocol::THREAD_STACK_DEFAULT,
                max_consolidator_inputs: 32,
                state_file: String::new(),
            },
            &crate::segsend::SegSend::none(),
        )
        .expect("a log that logs nothing");

        let beacon = BeaconSend::new(
            fifty(),
            // From a port of the system's choosing, to where the ground
            // socket above is bound.
            tcsprotocol::HostPort {
                address: "127.0.0.1".to_string(),
                port: 0,
            },
            tcsprotocol::HostPort {
                address: at.ip().to_string(),
                port: at.port(),
            },
            None,
            log,
            ConfigVersion::of_this_build(),
            ConfigDigest([0u8; 16]),
            LinkDigest([0u8; 16]),
            Checked::for_a_test(),
            Matched::at_a_start(),
        )
        .expect("a sender")
        .expect("an interval that sends");
        beacon.start();

        let mut buffer = [0u8; 65535];
        for expected in 1..=3u32 {
            // Waited on again where a signal interrupted it: another test in
            // this binary starts child processes, and a child exiting is
            // enough to interrupt a blocking receive. The link's own loops do
            // the same, for the same reason.
            let (size, _) = loop {
                match ground.recv_from(&mut buffer) {
                    Ok(got) => break got,
                    Err(ref e)
                        if e.kind() == std::io::ErrorKind::Interrupted =>
                    {
                        continue
                    }
                    Err(e) => panic!("a beacon: {e}"),
                }
            };
            let beacon = Beacon::read(&buffer[..size]).expect("a beacon");
            assert_eq!(
                beacon.sequence, expected,
                "beacon {expected} is numbered {}",
                beacon.sequence
            );
        }
    }

    /// Makes a ground socket, and a sender beaconing to it from a port of
    /// its own with `timing`, from a start.
    ///
    /// # Arguments
    ///
    /// * `timing` - How often the sender beacons.
    ///
    /// # Returns
    ///
    /// The ground socket, the sender, and whether the start is matched,
    /// which the test changes as a CONNECT or a RESTART would.
    ///
    /// # Panics
    ///
    /// If either socket cannot be made.
    fn sending(
        timing: BeaconTiming,
    ) -> (tcsos::net::UdpSocket, BeaconSend, Matched) {
        let (ground, sender, matched) = made(timing);
        sender.start();
        (ground, sender, matched)
    }

    /// Makes a ground socket, and a sender, not yet started, that will
    /// beacon to it from a port of its own with `timing`.
    ///
    /// # Arguments
    ///
    /// * `timing` - How often the sender is to beacon.
    ///
    /// # Returns
    ///
    /// The ground socket, the sender, and whether the start is matched.
    ///
    /// # Panics
    ///
    /// If either socket cannot be made.
    fn made(
        timing: BeaconTiming,
    ) -> (tcsos::net::UdpSocket, BeaconSend, Matched) {
        let matched = Matched::at_a_start();
        let ground = tcsos::net::UdpSocket::bind("127.0.0.1:0")
            .expect("a ground socket");
        let at = ground.local_addr().expect("where it is");
        let sender = BeaconSend::new(
            timing,
            tcsprotocol::HostPort {
                address: "127.0.0.1".to_string(),
                port: 0,
            },
            tcsprotocol::HostPort {
                address: at.ip().to_string(),
                port: at.port(),
            },
            None,
            TelemetryLog::disabled(),
            ConfigVersion::of_this_build(),
            ConfigDigest([0u8; 16]),
            LinkDigest([0u8; 16]),
            Checked::for_a_test(),
            matched.clone(),
        )
        .expect("a sender")
        .expect("an interval that sends");
        (ground, sender, matched)
    }

    /// A sender made sends nothing until it is started: it holds what its
    /// beacons go out of, so that tcspecial can make it as the vehicle opens
    /// and start it once the command links are, and a ground that answers
    /// the first beacon finds them open. Started, it hands that to its
    /// thread and beacons; started again, it does nothing more.
    #[test]
    fn a_sender_sends_nothing_until_it_is_started() {
        let (ground, sender, _matched) = made(BeaconTiming {
            default_interval: Duration::from_secs(60),
            reset_interval: Duration::from_secs(60),
        });
        let holding = |sender: &BeaconSend| {
            sender.unstarted.lock().expect("not poisoned").is_some()
        };
        assert!(holding(&sender), "made, it has not handed its socket on");
        assert_eq!(sender.sent.load(Ordering::SeqCst), 0);

        sender.start();
        assert!(!holding(&sender), "started, its thread has the socket");
        let first = next(&ground, Duration::from_secs(5)).expect("a beacon");
        assert_eq!(first.sequence, 1);

        // A second start is not a second thread: at a minute's interval,
        // nothing more arrives.
        sender.start();
        assert!(next(&ground, Duration::from_millis(200)).is_none());
    }

    /// Reads the next beacon to arrive.
    ///
    /// # Arguments
    ///
    /// * `ground` - The socket it arrives at.
    /// * `wait`   - How long to wait for it.
    ///
    /// # Returns
    ///
    /// The beacon, or `None` where none arrived within `wait`.
    ///
    /// # Panics
    ///
    /// If the timeout cannot be set or what arrives is not a beacon.
    fn next(ground: &tcsos::net::UdpSocket, wait: Duration) -> Option<Beacon> {
        ground.set_read_timeout(Some(wait)).expect("a timeout");
        let mut buffer = [0u8; 512];
        loop {
            match ground.recv_from(&mut buffer) {
                Ok((size, _)) => {
                    return Some(
                        Beacon::read(&buffer[..size]).expect("a beacon"),
                    )
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
    }

    /// Every start beacons fast until the MOC connects, and then at the
    /// default interval. A restart initiated sets the restart flag and sends
    /// one at once, fast again, and a CONNECT does not slow them or clear
    /// the flag after that.
    #[test]
    fn beacons_go_fast_across_a_restart_and_slow_when_the_moc_connects() {
        let fast = Duration::from_millis(20);
        let (ground, sender, matched) = sending(BeaconTiming {
            default_interval: Duration::from_secs(60),
            reset_interval: fast,
        });
        let wait = Duration::from_secs(5);
        for _ in 0..3 {
            let beacon =
                next(&ground, wait).expect("fast beacons as it starts");
            assert!(beacon.restart_flag, "every start begins with the flag");
        }
        matched.connected();
        sender.connected();
        // One goes at once, and one may already have been on its way; after
        // that, none for two minutes, and a quarter of a second is a dozen
        // fast ones.
        let _ = next(&ground, Duration::from_millis(100));
        let _ = next(&ground, Duration::from_millis(100));
        assert_eq!(
            next(&ground, Duration::from_millis(250)),
            None,
            "the beacons slowed when the MOC connected"
        );

        matched.restart_taken();
        sender.restart_initiated();
        let beacon = next(&ground, wait).expect("one at once");
        assert!(beacon.restart_flag, "set as the restart is taken");
        matched.connected();
        sender.connected();
        for _ in 0..3 {
            let beacon = next(&ground, wait).expect("fast until it ends");
            assert!(beacon.restart_flag, "until the process ends");
        }
    }

    /// A restart initiated returns only once a beacon carrying the restart
    /// flag has gone, since the process is replaced as soon as it returns:
    /// the beacon "at once" was the beacon thread's to send, and a restart
    /// that won the race against it sent none (the restart test's flake,
    /// 2026-12-13). Loopback delivers a datagram as it is sent, so the
    /// beacon is waiting at the ground when the call returns.
    #[test]
    fn a_restart_initiated_returns_once_a_flagged_beacon_has_gone() {
        let (ground, sender, matched) = sending(BeaconTiming {
            default_interval: Duration::from_secs(60),
            reset_interval: Duration::from_secs(60),
        });
        // The first start's beacon, at once, and then none for a minute.
        next(&ground, Duration::from_secs(5)).expect("the first beacon");
        matched.connected();
        sender.connected();
        next(&ground, Duration::from_secs(5)).expect("the connected one");

        matched.restart_taken();
        sender.restart_initiated();
        ground.set_nonblocking(true).expect("nonblocking");
        let mut buffer = [0u8; 512];
        let (size, _) = ground
            .recv_from(&mut buffer)
            .expect("a beacon had gone when the restart was let go on");
        let beacon = Beacon::read(&buffer[..size]).expect("a beacon");
        assert!(beacon.restart_flag, "set as the restart is taken");
    }

    /// A first start beacons with the restart flag set, and keeps it set
    /// until the start is matched, and clear after.
    #[test]
    fn a_first_start_carries_the_flag_until_it_is_matched() {
        let (ground, sender, matched) = sending(BeaconTiming {
            default_interval: Duration::from_millis(20),
            reset_interval: Duration::from_millis(20),
        });
        let wait = Duration::from_secs(5);
        for _ in 0..2 {
            let beacon = next(&ground, wait).expect("a beacon");
            assert!(beacon.restart_flag, "a first start is flagged");
        }
        matched.connected();
        sender.connected();
        // The one already on its way may still carry it; the one after
        // does not.
        let _ = next(&ground, wait);
        let beacon = next(&ground, wait).expect("a beacon");
        assert!(!beacon.restart_flag, "cleared by the match");
    }

    /// A `beacon.send` something else holds is refused when the sender is
    /// made, naming the setting, and is not left to a thread that would end
    /// without a word.
    #[test]
    fn a_beacon_address_that_cannot_be_bound_is_refused_at_the_start() {
        let held =
            tcsos::net::UdpSocket::bind("127.0.0.1:0").expect("a socket");
        let at = held.local_addr().expect("where it is");

        let refused = BeaconSend::new(
            fifty(),
            tcsprotocol::HostPort {
                address: at.ip().to_string(),
                port: at.port(),
            },
            tcsprotocol::HostPort {
                address: "127.0.0.1".to_string(),
                port: 9,
            },
            None,
            TelemetryLog::disabled(),
            ConfigVersion::of_this_build(),
            ConfigDigest([0u8; 16]),
            LinkDigest([0u8; 16]),
            Checked::for_a_test(),
            Matched::at_a_start(),
        );
        let said = match refused {
            Err(e) => e.to_string(),
            Ok(_) => panic!("{at} is held, and a sender was made from it"),
        };
        assert!(said.contains("beacon.send"), "{said}");
        assert!(said.contains(&at.to_string()), "{said}");
    }

    /// A `beacon.recv` that resolves to nothing is refused the same way.
    #[test]
    fn a_beacon_destination_that_does_not_resolve_is_refused_at_the_start() {
        let refused = BeaconSend::new(
            fifty(),
            tcsprotocol::HostPort {
                address: "127.0.0.1".to_string(),
                port: 0,
            },
            tcsprotocol::HostPort {
                address: "no-such-host.invalid".to_string(),
                port: 5550,
            },
            None,
            TelemetryLog::disabled(),
            ConfigVersion::of_this_build(),
            ConfigDigest([0u8; 16]),
            LinkDigest([0u8; 16]),
            Checked::for_a_test(),
            Matched::at_a_start(),
        );
        let said = match refused {
            Err(e) => e.to_string(),
            Ok(_) => panic!("a sender was made to nowhere"),
        };
        assert!(said.contains("beacon.recv"), "{said}");
    }
}
