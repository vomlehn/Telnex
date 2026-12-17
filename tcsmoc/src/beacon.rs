//! Listening for a spacecraft's beacons.
//!
//! A beacon says that tcspecial is running, which build it is, which version
//! of a configuration it is serving and the digest of the files it read. It
//! arrives on its own, every `beacon.default_interval`, over a socket of its
//! own, and it keeps arriving whether or not a ground station has connected --
//! so it is the one thing a ground station can know about a spacecraft without
//! having asked it anything.
//!
//! What a ground station does with that divides in two, and this is the half
//! that is not a window.
//!
//! * The facts: what a datagram turned out to be, what its number says about
//!   the ones before it, whether the configuration it announces is the one
//!   this station read, and how long ago the last one was.
//! * The look: a colour, an indicator that blinks, a line of text in a box.
//!
//! Only the first is here. The second needs a toolkit and a window to put it
//! in, and lives in `tcs-ui`, whose panel shows what this reports. They are
//! separated because the facts outlast any one window: tcs-moc shows them in a
//! panel beside its command link, the `beacon` example shows the same panel
//! and nothing else, and a ground station with no window at all -- a logger, a
//! test -- wants them with no toolkit linked in.
//!
//! # Staleness
//!
//! A beacon is not a request and is not answered, so the only thing that ever
//! happens is that one fails to arrive. How long ago the last one was is
//! therefore the whole of the state, and what a ground station shows is how
//! that age has grown, through four stages: Unheard, Heard, Aging and
//! Waiting -- see [`Stage::label`]. [`Schedule`] is those stages and how
//! long each lasts, with no colours in it -- a stage is what is true, and
//! which colour says so is the window's business.
//!
//! The stages also decide how long to wait on the socket. A station whose
//! indicator blinks has to wake up to blink it even when nothing arrives, so
//! [`Showing::until`] is how long until the next change and is what the read
//! timeout is set to.

use std::fmt::Write as _;
use std::io;
use tcsos::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use tcsos::time::{Duration, SystemTime};

use tcsprotocol::beacon::FlightCheck;
use tcsprotocol::graph::link_table::LinkDigest;
use tcsprotocol::{
    came_from, Beacon, BeaconError, ConfigDigest, ConfigVersion,
    InterfaceDigest, Timestamp, NO_TRANSFER_TIME,
};

/// Where beacons come from and where they are received.
///
/// The shared library's [`tcsprotocol::BeaconLink`], under the name this
/// module uses for it: one type for the pair, so that the end that sends and
/// the end that listens cannot come to disagree about where the link is. Taken
/// from the configuration rather than stated again by a ground station, because
/// a station listening where the spacecraft is not sending hears nothing and
/// says nothing about why.
pub use tcsprotocol::BeaconLink as Link;

/// The beacon interval the standard schedule is for: see
/// [`Schedule::for_interval`].
pub const STANDARD_INTERVAL: Duration = Duration::from_secs(5);

/// How many beacons in a row have gone missing when the steady green
/// indicator starts to blink. One missed leaves it steady: one lost datagram
/// is a network and not a spacecraft.
pub const BLINKING_AFTER_MISSED: u32 = 2;

/// How many beacons in a row have gone missing when the indicator turns
/// yellow, [`Stage::Aging`]: too many to be a network, and worth an
/// operator's attention.
pub const AGING_AFTER_MISSED: u32 = 4;

/// How many beacons in a row have gone missing when the indicator turns red,
/// [`Stage::Waiting`]: the spacecraft is not being heard from.
pub const WAITING_AFTER_MISSED: u32 = 8;

/// Counts the beacons that have gone missing since the last one arrived:
/// one for each interval that has passed in full, a beacon being missed
/// once the next one is due and has not come.
///
/// What [`Schedule::for_interval`] counts in.
///
/// # Arguments
///
/// * `elapsed`  - How long ago the last beacon arrived.
/// * `interval` - How often the vehicle beacons.
///
/// # Returns
///
/// How many are missing; nought for an interval of nought, which is no
/// interval to count in.
pub fn missed(elapsed: Duration, interval: Duration) -> u128 {
    if interval.is_zero() {
        return 0;
    }
    elapsed.as_nanos() / interval.as_nanos()
}

/// How stale the last beacon is.
///
/// Named by what is true of the spacecraft rather than by what the window
/// does about it. A colour is a way of saying one of these, and not the only
/// one: a program acts on [`Contact`], an operator reads an indicator, and a
/// log line would write the word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// No beacon has arrived, or the last one is in the future -- a clock
    /// that moved, which is no reading at all.
    Unheard,
    /// One arrived recently enough to count: the spacecraft is being heard
    /// from.
    ///
    /// Recently enough allows for a beacon that did not arrive, one lost
    /// datagram being a network rather than a spacecraft. The standard
    /// schedule holds this stage until [`AGING_AFTER_MISSED`] beacons have
    /// been missed, four intervals, steady for the first two and blinking
    /// for the rest -- an indicator that has begun to blink says the
    /// beacons are aging, which is worth noticing before it is worth
    /// doubting. A station's match ends when it does: see
    /// [`crate::matched`].
    Heard,
    /// Late enough that contact is not claimed, and not so late that it is
    /// [`Stage::Waiting`].
    ///
    /// Several beacons have not arrived. Nothing says whether the spacecraft,
    /// the link or this station is the reason, which is why the stage is
    /// named for what is known.
    Aging,
    /// Long enough that nothing is being heard from the spacecraft: the
    /// ground is waiting for it to be heard from again.
    Waiting,
}

impl Stage {
    /// Whether the spacecraft is being heard from at this stage.
    ///
    /// [`Stage::Heard`] and nothing else. It is the one question a program can
    /// act on: a panel may go on showing what a command implied only while the
    /// spacecraft is still being heard from, because a status nobody can
    /// confirm is a status nobody knows. An aging beacon is not a confirmed
    /// one, so the line is drawn where the indicator stops saying all is
    /// well.
    pub fn in_contact(self) -> bool {
        matches!(self, Stage::Heard)
    }

    /// Names this stage where a person reads it: a window's line, a log, the
    /// documentation. The one place the four words are written, so that
    /// every station calls a stage the same thing.
    ///
    /// # Returns
    ///
    /// The stage's name, capitalized.
    pub fn label(self) -> &'static str {
        match self {
            Stage::Unheard => "Unheard",
            Stage::Heard => "Heard",
            Stage::Aging => "Aging",
            Stage::Waiting => "Waiting",
        }
    }
}

/// Whether the spacecraft is still being heard from.
///
/// [`Stage::in_contact`] in the form the rest of a program passes around.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contact {
    /// Beacons are arriving, or the last one is recent enough to count.
    Made,
    /// None has arrived, or the last one is old enough not to.
    Lost,
}

impl Contact {
    /// Tells what contact a stage amounts to.
    ///
    /// # Arguments
    ///
    /// * `stage` - How stale the last beacon is.
    ///
    /// # Returns
    ///
    /// `Contact::Made` for a stage of contact, `Contact::Lost` for any
    /// other.
    pub fn at(stage: Stage) -> Contact {
        if stage.in_contact() {
            Contact::Made
        } else {
            Contact::Lost
        }
    }
}

/// How long an indicator is on and off while it blinks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blink {
    pub on: Duration,
    pub off: Duration,
}

/// One stage of staleness and how long it lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// How long after the step before it this one holds.
    pub holds: Duration,
    /// What is true of the spacecraft while it does.
    pub stage: Stage,
    /// Whether what shows it blinks, and how fast. `None` is steady.
    ///
    /// Here rather than in the window because the blink decides when there is
    /// something to do: a station whose indicator blinks must wake to blink
    /// it, so the rate is what a read timeout is worked out from.
    pub blink: Option<Blink>,
}

/// The stages a beacon's age passes through, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    steps: Vec<Step>,
}

/// What to show, for an age.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Showing {
    /// How stale the last beacon is.
    pub stage: Stage,
    /// Whether an indicator showing it is lit now. A steady stage is always
    /// lit; a blinking one is lit for `on` and dark for `off`.
    pub lit: bool,
    /// How long until this changes by itself, where it will.
    ///
    /// `None` is a stage that will not change without a beacon: nothing has
    /// been heard, or the last stage has been reached and does not blink.
    /// That is what a socket may wait on indefinitely.
    pub until: Option<Duration>,
}

impl Showing {
    /// Nothing heard, and nothing to wait for but a beacon.
    const UNHEARD: Showing = Showing {
        stage: Stage::Unheard,
        lit: true,
        until: None,
    };
}

impl Schedule {
    /// A schedule of these steps, in order of age.
    pub fn of(steps: Vec<Step>) -> Schedule {
        Schedule { steps }
    }

    /// The schedule for a vehicle that beacons every five seconds:
    /// [`Schedule::for_interval`] of [`STANDARD_INTERVAL`].
    pub fn standard() -> Schedule {
        Schedule::for_interval(STANDARD_INTERVAL)
    }

    /// What tcs-moc shows, and what the `beacon` and `ping` examples show, for
    /// a vehicle that beacons every `interval`.
    ///
    /// Counted in beacons missed -- see [`missed`] -- because that is what
    /// the indicator says: a second late means one thing for a vehicle that
    /// beacons every second and another for one that beacons every minute,
    /// and a number of beacons means the same for both.
    ///
    /// | Beacons missed | Stage            | Indicator       |
    /// |----------------|------------------|-----------------|
    /// | 0 or 1         | [`Stage::Heard`]  | steady green    |
    /// | 2 or 3         | [`Stage::Heard`]  | blinking green  |
    /// | 4 to 7         | [`Stage::Aging`]  | blinking yellow |
    /// | 8 or more      | [`Stage::Waiting`] | blinking red    |
    ///
    /// The thresholds are [`BLINKING_AFTER_MISSED`], [`AGING_AFTER_MISSED`]
    /// and [`WAITING_AFTER_MISSED`]. For a five-second beacon that is ten
    /// seconds steady, ten more blinking and twenty aging.
    ///
    /// Every blink is half a second on and half a second off, whatever the
    /// interval: how fast an indicator flashes is for the eye, not for the
    /// beacon, so a blinking indicator changes twice a second at every stage
    /// and the colour alone says which stage it is.
    ///
    /// The last step never ends. A schedule whose steps ran out would leave
    /// the oldest reading looking like the newest -- see [`Schedule::at`] --
    /// so the last one holds for ever, and blinks, because an indicator that
    /// has stopped changing is one an operator stops reading.
    ///
    /// # Arguments
    ///
    /// * `interval` - How often the vehicle beacons. An interval of nought
    ///                is no interval to count in, and gets the standard
    ///                schedule.
    ///
    /// # Returns
    ///
    /// The schedule.
    pub fn for_interval(interval: Duration) -> Schedule {
        let interval = if interval.is_zero() {
            STANDARD_INTERVAL
        } else {
            interval
        };
        // A step lasts from one count of missed beacons to the next: so many
        // whole intervals, held at the longest a step can be rather than
        // wrapping for an interval too long to multiply.
        let missing = |from: u32, to: u32| {
            interval.checked_mul(to - from).unwrap_or(Duration::MAX)
        };
        let blink = Some(Blink {
            on: Duration::from_millis(500),
            off: Duration::from_millis(500),
        });

        Schedule::of(vec![
            Step {
                holds: missing(0, BLINKING_AFTER_MISSED),
                stage: Stage::Heard,
                blink: None,
            },
            Step {
                holds: missing(BLINKING_AFTER_MISSED, AGING_AFTER_MISSED),
                stage: Stage::Heard,
                blink,
            },
            Step {
                holds: missing(AGING_AFTER_MISSED, WAITING_AFTER_MISSED),
                stage: Stage::Aging,
                blink,
            },
            Step {
                holds: Duration::MAX,
                stage: Stage::Waiting,
                blink,
            },
        ])
    }

    /// The steps, for a window that colours them.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// How long contact is held after a beacon.
    ///
    /// The leading run of steps whose stage counts as contact. A later step of
    /// such a stage is not part of it and there is no sense in one: these are
    /// read in order and say how stale the last beacon is, so a stage
    /// returning after an older one would be an indicator going backwards.
    ///
    /// # Returns
    ///
    /// The sum of those steps' lengths, held at the longest a duration can
    /// be.
    pub fn while_in_contact(&self) -> Duration {
        let mut held = Duration::ZERO;
        for step in &self.steps {
            if !step.stage.in_contact() {
                break;
            }
            held = held.saturating_add(step.holds);
        }
        held
    }

    /// What to show for a beacon received this long ago.
    ///
    /// An age past the last step is the last step, which the standard
    /// schedule makes unreachable by not ending.
    ///
    /// # Arguments
    ///
    /// * `elapsed` - How long ago the beacon was received.
    ///
    /// # Returns
    ///
    /// The stage, whether the indicator is lit, and how long until that
    /// changes. A schedule of no steps shows nothing heard.
    pub fn at(&self, elapsed: Duration) -> Showing {
        let mut from = Duration::ZERO;

        for step in &self.steps {
            let ends = from.saturating_add(step.holds);
            if elapsed >= ends && step.holds != Duration::MAX {
                from = ends;
                continue;
            }

            let left = ends.saturating_sub(elapsed);
            let Some(blink) = step.blink else {
                return Showing {
                    stage: step.stage,
                    lit: true,
                    until: Some(left),
                };
            };

            // Where in the blink this age falls. Worked out in nanoseconds
            // because the cycle may be any length and a remainder is the only
            // way to ask.
            let cycle = blink.on.saturating_add(blink.off).as_nanos();
            if cycle == 0 {
                return Showing {
                    stage: step.stage,
                    lit: true,
                    until: Some(left),
                };
            }
            let into = elapsed.saturating_sub(from).as_nanos() % cycle;
            let on = blink.on.as_nanos();
            let (lit, until) = if into < on {
                (true, Duration::from_nanos((on - into) as u64))
            } else {
                (false, Duration::from_nanos((cycle - into) as u64))
            };

            return Showing {
                stage: step.stage,
                lit,
                until: Some(until.min(left)),
            };
        }

        Showing::UNHEARD
    }

    /// What to show, given when the last beacon arrived and the time now.
    ///
    /// Nothing heard is [`Stage::Unheard`], and so is a last beacon in the
    /// future: a clock that has moved leaves an age that cannot be worked
    /// out, and that is not a reason to claim anything about the spacecraft.
    ///
    /// # Arguments
    ///
    /// * `last` - When the last beacon arrived, or `None` if none has.
    /// * `now`  - The time now.
    ///
    /// # Returns
    ///
    /// What to show, as [`Schedule::at`] gives it.
    pub fn after(&self, last: Option<SystemTime>, now: SystemTime) -> Showing {
        let Some(last) = last else {
            return Showing::UNHEARD;
        };
        let Ok(elapsed) = now.duration_since(last) else {
            return Showing::UNHEARD;
        };
        self.at(elapsed)
    }

    /// Whether the spacecraft is being heard from, for a beacon this old.
    ///
    /// Against the leading run of stages and not against the stage this age
    /// falls in -- see [`Schedule::while_in_contact`]. The two differ only for
    /// a schedule that returns to a stage of contact after leaving it, which
    /// is a schedule saying the spacecraft is heard from again because time
    /// has passed. The run is what contact means.
    ///
    /// # Arguments
    ///
    /// * `elapsed` - How long ago the beacon was received.
    ///
    /// # Returns
    ///
    /// `Contact::Made` within [`Schedule::while_in_contact`] of it, and
    /// `Contact::Lost` after.
    pub fn contact(&self, elapsed: Duration) -> Contact {
        if elapsed < self.while_in_contact() {
            Contact::Made
        } else {
            Contact::Lost
        }
    }

    /// Whether the spacecraft is being heard from, `now`.
    ///
    /// Nothing heard is [`Contact::Lost`], and so is a last beacon in the
    /// future: an age that cannot be worked out is not a reason to claim
    /// contact.
    ///
    /// # Arguments
    ///
    /// * `last` - When the last beacon arrived, or `None` if none has.
    /// * `now`  - The time now.
    ///
    /// # Returns
    ///
    /// Whether contact is made, as [`Schedule::contact`] says.
    pub fn contact_at(
        &self,
        last: Option<SystemTime>,
        now: SystemTime,
    ) -> Contact {
        let Some(last) = last else {
            return Contact::Lost;
        };
        let Ok(elapsed) = now.duration_since(last) else {
            return Contact::Lost;
        };
        self.contact(elapsed)
    }
}

/// What an indicator of a beacon's age shows: one of five colours, each
/// beside the stage's label, which says the same in words.
///
/// Here, with the stages, rather than in a window library, so that every
/// station -- Slint's, Tk's, a C program's -- shows a stage in the same
/// colour and says the same of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lamp {
    /// Nothing is known: no beacon has arrived, or the station has stopped
    /// listening. Grey, `#c4c4c4`.
    Unknown,
    /// An indicator that has shown a colour and is not showing one now: the
    /// dark half of a blink, once a beacon has arrived. White and not grey,
    /// so that grey keeps the one meaning it had -- nothing has been heard
    /// yet -- and an indicator that has been heard from never goes back to
    /// looking as if it had not.
    Off,
    /// All is well: the spacecraft is being heard from.
    ///
    /// A deeper green, `#22c55e`, rather than pure green, which is harsh on a
    /// white window and so nearly as light as white -- 1.37 to one -- that its
    /// blink was faint. This is 2.28 to one, so the blink is plain, and still
    /// less than red's, which is to be acted on.
    Well,
    /// Worth looking at.
    ///
    /// A golden yellow, `#ffe100`, rather than pure yellow. A blinking
    /// indicator alternates with [`Lamp::Off`], which is white, and pure
    /// yellow is so nearly as light as white -- a contrast of 1.07 to one --
    /// that its blink could hardly be seen, the one stage that asks to be
    /// looked at being the hardest to see. This is 1.31 to one, enough for
    /// the blink to show, and is still read as yellow rather than amber: a
    /// yellow with more red in it, which would blink more plainly, was read
    /// as on its way to orange, and so to something nearer red. The price is
    /// a blink less plain than green's, at 2.28.
    Watch,
    /// Wrong. Red, `#ff0000`.
    Wrong,
}

impl Lamp {
    /// What an indicator shows for a stage of staleness, `heard` saying
    /// whether a beacon has ever arrived.
    ///
    /// Green while the spacecraft is being heard from, yellow once it is
    /// late enough that contact is not claimed, red once nothing is being
    /// heard, and grey before anything has arrived. Grey is for that and
    /// nothing else: once a beacon has arrived the indicator has shown a
    /// colour, and wherever it shows none after that it is white. So the dark
    /// half of a blink is white -- a blinking indicator is one colour going
    /// dark and back, rather than two colours alternating, because two would
    /// read as two different things being said -- and so is a last beacon
    /// that a moved clock puts in the future.
    ///
    /// `heard` is [`Pass::at`] having a time in it, which it keeps for good
    /// once a beacon arrives. A beacon arriving is always shown in a colour,
    /// being [`Stage::Heard`], so the indicator has been coloured exactly
    /// when `heard` is true and no state of its own need be kept.
    ///
    /// No red for the stages in between, and no green for the last: red is
    /// for a condition somebody must act on, and an indicator that is red
    /// whenever a datagram is late is an indicator nobody reads.
    ///
    /// # Arguments
    ///
    /// * `showing` - The stage of staleness the beacon is at, and whether
    ///               the indicator is lit or in the dark half of a blink.
    /// * `heard`   - Whether a beacon has ever arrived.
    ///
    /// # Returns
    ///
    /// The lamp.
    pub fn of(showing: &Showing, heard: bool) -> Lamp {
        let dark = if heard { Lamp::Off } else { Lamp::Unknown };
        if !showing.lit {
            return dark;
        }
        match showing.stage {
            Stage::Unheard => dark,
            Stage::Heard => Lamp::Well,
            Stage::Aging => Lamp::Watch,
            Stage::Waiting => Lamp::Wrong,
        }
    }

    /// The lamp's colour.
    ///
    /// # Returns
    ///
    /// Its red, green and blue, each 0 to 255.
    pub fn rgb(self) -> (u8, u8, u8) {
        match self {
            Lamp::Unknown => (196, 196, 196),
            Lamp::Off => (255, 255, 255),
            Lamp::Well => (0x22, 0xc5, 0x5e),
            Lamp::Watch => (255, 225, 0),
            Lamp::Wrong => (255, 0, 0),
        }
    }
}

/// What the message line says before any beacon has arrived.
///
/// Said rather than left empty, because an empty line next to a label reads as
/// a line the program has not filled in rather than one the spacecraft has
/// not.
pub const NO_BEACON_MESSAGE: &str = "<none>";

/// Shows when a beacon arrived, as a window shows it.
///
/// The time it arrived at the ground station, not a time the spacecraft put in
/// it: what the line is read for is whether beacons are still coming, and a
/// spacecraft whose clock had stopped would otherwise look as though its
/// beacons had. Shown the way every other time is, by the one function that
/// shows them.
///
/// # Arguments
///
/// * `at` - When it arrived, or `None` if none has.
///
/// # Returns
///
/// The time of day, or the placeholder for no time.
pub fn received_at(at: Option<SystemTime>) -> String {
    match at {
        Some(at) => Timestamp::at(at).time_of_day(),
        None => NO_TRANSFER_TIME.to_string(),
    }
}

/// What one end of the link is running and reading, as one line.
///
/// Two things, each labelled: the version of the software and the digest of
/// the files it read. A configuration states no version of its own; the
/// digest is what says which one it is.
///
/// ```text
/// tcspecial v0.1.0 sha256 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
/// ```
///
/// The version is three decimal parts, as it goes on the link -- a byte each
/// -- and the digest is the hex of its thirty-two bytes, a SHA-256's, with
/// nothing between them.
///
/// One function because two messages carry these facts: a beacon, which
/// arrives on its own, and the answer to a CONNECT, which is asked for. They
/// say the same thing about the same spacecraft, so they are read against each
/// other, and two format strings would eventually disagree about how to write
/// one of them.
pub fn what_it_read(version: ConfigVersion, digest: ConfigDigest) -> String {
    let mut said = String::new();
    write_what_it_read(version, digest, &mut said);
    said
}

/// [`what_it_read`], written onto the end of `out`: how a pass says it
/// without allocating.
fn write_what_it_read(
    version: ConfigVersion,
    digest: ConfigDigest,
    out: &mut String,
) {
    let _ = write!(out, "tcspecial v{version} sha256 {digest}");
}

/// The room a pass keeps for what a beacon said, which is what any of them
/// says: two digests and a version where the configuration differs, and
/// forty characters of what could not be read, each up to four bytes, where
/// it is not a beacon at all.
const SAID_BYTES: usize = 256;

/// How many remarks, and how many warnings, a pass has room for before it
/// allocates. A pass makes at most two remarks -- a configuration that
/// differs or agrees again, and beacons missed or a restart -- and one
/// warning.
const REMARKS_AT_ONCE: usize = 4;

/// What is remarked when the beacons agree with this station again: the
/// configuration it read, what it worked out of it and its interface.
pub const AGREES_AGAIN: &str =
    "tcspecial is serving the configuration this MOC read again, worked out \
     alike, in the same interface";

/// What a datagram on the beacon link turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    /// What a window shows for it.
    pub message: String,
    /// The beacon's own number, if it was a beacon this build can read.
    pub sequence: Option<u32>,
    /// Whether its restart flag was set: the vehicle has started, or taken a
    /// RESTART, and has not been matched since.
    pub restart_flag: bool,
    /// Whether its flight check said flight code and nothing else; false
    /// for test code, and for a datagram that was no beacon.
    pub flight: bool,
    /// Whether its memory flag said the vehicle's memory is locked into
    /// RAM; false where it is not, and for a datagram that was no beacon.
    pub memory_locked: bool,
    /// Whether its status flag said the station should send QUERY_STATUS:
    /// something the vehicle's status answers for is wrong. False for a
    /// datagram that was no beacon.
    pub ask_status: bool,
    /// What is wrong with the configuration it announces, what it worked
    /// out of it or the interface it speaks, if anything: see [`Mismatch`].
    pub differs: Option<String>,
}

/// What a beacon says that this station does not agree with: the first of
/// them, in the order a person would look into them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mismatch {
    /// The configuration tcspecial is serving is not the one this station
    /// read: tcspecial's digest and this station's.
    Configuration(ConfigDigest, ConfigDigest),
    /// tcspecial speaks another interface than this station's build: its
    /// interface digest and this build's.
    Interface(InterfaceDigest, InterfaceDigest),
    /// tcspecial worked the same configuration out otherwise than this
    /// station did -- its ports, APIDs, message IDs or consolidations: its
    /// link digest and this station's. The two were built from versions of
    /// tcsprotocol that work them out differently.
    Links(LinkDigest, LinkDigest),
    /// tcspecial says it has test code in its run or its build, and this
    /// station is run as flight, under `simulate: none`: see
    /// [`Beacons::flying`].
    TestCode,
}

impl Mismatch {
    /// Finds what a beacon says that this station does not agree with.
    ///
    /// # Arguments
    ///
    /// * `beacon`   - The beacon.
    /// * `expected` - This station's configuration digest, or `None` where
    ///                it has none to compare with.
    /// * `links`    - This station's link digest, or `None` where it has
    ///                none.
    /// * `flying`   - Whether this station is run as flight, so that a
    ///                beacon saying `test` is a mismatch.
    ///
    /// # Returns
    ///
    /// The first thing that differs, or `None` where nothing does. The
    /// interface is compared whatever else the station has: it is this
    /// build's.
    pub fn of(
        beacon: &Beacon,
        expected: Option<ConfigDigest>,
        links: Option<LinkDigest>,
        flying: bool,
    ) -> Option<Mismatch> {
        let interface = InterfaceDigest::of_this_build();
        if let Some(ours) = expected.filter(|ours| *ours != beacon.digest) {
            return Some(Mismatch::Configuration(beacon.digest, ours));
        }
        if beacon.interface != interface {
            return Some(Mismatch::Interface(beacon.interface, interface));
        }
        if let Some(ours) = links.filter(|ours| *ours != beacon.links) {
            return Some(Mismatch::Links(beacon.links, ours));
        }
        if flying && beacon.flight_check == FlightCheck::Test {
            return Some(Mismatch::TestCode);
        }
        None
    }

    /// What is said of it, written onto the end of `out`: what differs,
    /// naming both, in capitals, so that it is seen.
    ///
    /// # Arguments
    ///
    /// * `out` - Where it is written.
    fn write(&self, out: &mut String) {
        match self {
            Mismatch::Configuration(theirs, ours) => {
                write_differs(*theirs, *ours, out)
            }
            Mismatch::Interface(theirs, ours) => {
                let _ = write!(
                    out,
                    "INTERFACE DIFFERS: tcspecial speaks interface {theirs}, \
                     and this MOC {ours}"
                );
            }
            Mismatch::Links(theirs, ours) => {
                let _ = write!(
                    out,
                    "LINKS DIFFER: tcspecial worked links {theirs} out of \
                     the configuration, and this MOC {ours}"
                );
            }
            Mismatch::TestCode => out.push_str(
                "TEST CODE: tcspecial says it has test code in its run or \
                 its build, and this MOC is run as flight, \
                 simulate: none",
            ),
        }
    }

    /// What a window that asks whether to go on says above what differs:
    /// what it means, in a few words.
    ///
    /// # Returns
    ///
    /// The heading.
    pub fn heading(&self) -> &'static str {
        match self {
            Mismatch::Configuration(..) => {
                "tcspecial is serving a different configuration"
            }
            Mismatch::Interface(..) => "tcspecial speaks a different interface",
            Mismatch::Links(..) => {
                "tcspecial worked the configuration out differently"
            }
            Mismatch::TestCode => "tcspecial is running test code",
        }
    }

    /// What is said of it, as a string of its own.
    pub fn said(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
}

/// Reads a datagram from the beacon link, comparing the digest it carries
/// with this station's own.
///
/// # Arguments
///
/// * `datagram` - What arrived on the beacon link.
/// * `expected` - This station's own configuration digest, or `None`
///                where it has none to compare with.
///
/// # Returns
///
/// What the datagram turned out to be, and what a window shows for it.
pub fn hear(datagram: &[u8], expected: Option<ConfigDigest>) -> Heard {
    let mut message = String::new();
    let reading = read_into(datagram, expected, None, false, &mut message);
    Heard {
        message,
        sequence: reading.sequence,
        restart_flag: reading.beacon.is_some_and(|beacon| beacon.restart_flag),
        flight: reading
            .beacon
            .is_some_and(|beacon| beacon.flight_check == FlightCheck::Flight),
        memory_locked: reading
            .beacon
            .is_some_and(|beacon| beacon.memory_locked),
        ask_status: reading.beacon.is_some_and(|beacon| beacon.ask_status),
        differs: reading.mismatch.map(|mismatch| mismatch.said()),
    }
}

/// What [`hear`] finds in a datagram, but for the message, which it writes.
struct Reading {
    /// The beacon's own number, if it was a beacon this build can read.
    sequence: Option<u32>,
    /// The beacon, if it was one this build can read.
    beacon: Option<Beacon>,
    /// What it says that this station does not agree with.
    mismatch: Option<Mismatch>,
}

/// [`hear`], with the message written into `message` in place of what it
/// held: how a pass hears a beacon allocating nothing of its own. Unpacking
/// it does allocate, and says so: see [`Beacon::read`].
///
/// # Arguments
///
/// * `datagram` - What arrived on the beacon link.
/// * `expected` - This station's own configuration digest, or `None`
///                where it has none to compare with.
/// * `links`    - This station's own link digest, or `None` where it has
///                none to compare with.
/// * `flying`   - Whether this station is run as flight: see
///                [`Beacons::flying`].
/// * `message`  - Where what a window shows for it is written, cleared
///                first.
///
/// # Returns
///
/// What else was found in the datagram.
fn read_into(
    datagram: &[u8],
    expected: Option<ConfigDigest>,
    links: Option<LinkDigest>,
    flying: bool,
    message: &mut String,
) -> Reading {
    message.clear();
    let read = Beacon::read(datagram);
    let beacon = read.as_ref().ok();
    let mismatch =
        beacon.and_then(|beacon| Mismatch::of(beacon, expected, links, flying));
    if let Some(mismatch) = mismatch {
        mismatch.write(message);
        message.push_str(" -- ");
    }
    write_message(datagram, &read, message);
    Reading {
        sequence: beacon.map(|beacon| beacon.sequence),
        beacon: beacon.copied(),
        mismatch,
    }
}

/// Tells whether the configuration tcspecial announces is the one this
/// station read.
///
/// Different digests are different configurations -- a node, an attribute or a
/// node id that is not the same -- so what this station says about where
/// each source's data arrives may not be where the vehicle sends it.
///
/// # Arguments
///
/// * `theirs` - The digest tcspecial computed from the files it read and
///              sent in its beacon.
/// * `ours`   - The one this station computed from the files it read.
///
/// # Returns
///
/// What to say of the difference, naming both digests, or `None` when they
/// agree.
pub fn differs(theirs: ConfigDigest, ours: ConfigDigest) -> Option<String> {
    (theirs != ours).then(|| {
        let mut why = String::new();
        write_differs(theirs, ours, &mut why);
        why
    })
}

/// What [`differs`] says, written onto the end of `out`.
fn write_differs(theirs: ConfigDigest, ours: ConfigDigest, out: &mut String) {
    let _ = write!(
        out,
        "CONFIGURATION DIFFERS: tcspecial is serving sha256 {theirs}, and this \
         MOC read sha256 {ours}"
    );
}

/// What a beacon said, as a window shows it.
///
/// A datagram this cannot read is shown as what arrived, cut short. Something
/// else is sending to this address, or something is sending a beacon this
/// build does not understand, and either is worth seeing on the line rather
/// than hidden behind a green indicator.
pub fn message_of(datagram: &[u8]) -> String {
    let mut said = String::new();
    write_message(datagram, &Beacon::read(datagram), &mut said);
    said
}

/// How many characters of a datagram that cannot be read are shown.
const UNREADABLE_SHOWN: usize = 40;

/// [`message_of`], for a datagram already read as `read`, written onto the
/// end of `out`.
///
/// What cannot be read is shown as `String::from_utf8_lossy` would show it,
/// a replacement character for each stretch that is not UTF-8, but a
/// character at a time, so that nothing is made to show it.
///
/// # Arguments
///
/// * `datagram` - What arrived on the beacon link.
/// * `read`     - What reading it as a beacon came to.
/// * `out`      - What the message is written onto the end of.
fn write_message(
    datagram: &[u8],
    read: &Result<Beacon, BeaconError>,
    out: &mut String,
) {
    match read {
        Ok(beacon) => {
            write_what_it_read(beacon.version, beacon.digest, out);
            out.push_str(flight_check_said(beacon.flight_check));
            if !beacon.memory_locked {
                out.push_str(UNLOCKED_SAID);
            }
            if beacon.ask_status {
                out.push_str(ASK_STATUS_SAID);
            }
            if beacon.restart_flag {
                out.push_str(RESTART_FLAG_SAID);
            }
        }
        Err(_) => {
            out.push_str("unreadable: ");
            let mut text = datagram.utf8_chunks().flat_map(|chunk| {
                let bad = (!chunk.invalid().is_empty())
                    .then_some(char::REPLACEMENT_CHARACTER);
                chunk.valid().chars().chain(bad)
            });
            for c in text.by_ref().take(UNREADABLE_SHOWN) {
                out.push(c);
            }
            if text.next().is_some() {
                out.push_str("...");
            }
        }
    }
}

/// What a beacon's number says about the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counted {
    /// The first beacon this station has heard.
    First,
    /// The one after the last: nothing was missed.
    Next,
    /// This many beacons did not arrive.
    Missed(u32),
    /// The numbering went back, which is a spacecraft that restarted: the
    /// count is the sender's, and starts again at one when tcspecial does.
    Restarted,
    /// The same number as the last: the radio delivered it twice. It counts
    /// for nothing.
    Repeated,
}

/// Tells what a beacon numbered `now` says about the beacons since the one
/// numbered `last`.
///
/// This is what the number is for. A beacon says nothing but that the
/// spacecraft is alive, and without a number a ground station cannot tell a
/// beacon it missed -- a lost datagram, a network that dropped it -- from one
/// the spacecraft never sent. The age says how long ago the last one was; this
/// says how many there should have been.
///
/// The link delivers in order, so a number that goes back is a start and not a
/// beacon delayed: see "What is assumed" in `docs/tcspecial-design.rst`. A
/// count that wraps would also go back, after 2^32 beacons, which at five
/// seconds each is six centuries.
///
/// # Arguments
///
/// * `last` - The last beacon's number, or `None` for none.
/// * `now`  - This one's.
///
/// # Returns
///
/// What happened in between.
pub fn counted(last: Option<u32>, now: u32) -> Counted {
    match last {
        None => Counted::First,
        Some(last) if now == last => Counted::Repeated,
        Some(last) if now < last => Counted::Restarted,
        Some(last) if now == last + 1 => Counted::Next,
        Some(last) => Counted::Missed(now - last - 1),
    }
}

/// What a beacon's message says after what the vehicle read, of its flight
/// check: `FLIGHT` for flight code and nothing else, `TEST` for test code in
/// its run or its build. Said of every beacon, as every beacon says it.
///
/// # Arguments
///
/// * `check` - What the beacon's flight check says.
///
/// # Returns
///
/// The words, with the comma before them.
pub fn flight_check_said(check: FlightCheck) -> &'static str {
    match check {
        FlightCheck::Flight => ", FLIGHT",
        FlightCheck::Test => ", TEST",
    }
}

/// What a beacon's message says after its flight check where its memory
/// flag says the vehicle's memory is not locked into RAM: it runs, without
/// the lock. See "Locking memory" in `docs/tcspecial.rst`.
pub const UNLOCKED_SAID: &str = ", MEMORY NOT LOCKED";

/// What it says after that where its status flag says to send QUERY_STATUS:
/// something the vehicle's status answers for is wrong. See
/// [`crate::client::TcsClient::query_status`].
pub const ASK_STATUS_SAID: &str = ", ASK STATUS";

/// What a beacon's message says after what the vehicle read while its
/// restart flag is set: that it has started, or taken a RESTART, and has not
/// been matched since.
pub const RESTART_FLAG_SAID: &str = ", RESTARTED, NOT YET MATCHED";

/// What a pass of the loop found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arrived {
    /// A beacon, which said what the pass's [`Pass::said`] says.
    Beacon,
    /// Nothing, for as long as the pass waited.
    Nothing,
    /// The socket failed, which says nothing about the spacecraft.
    Broken,
}

/// What one pass of the loop leaves to be shown and said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pass {
    /// What this pass found.
    pub arrived: Arrived,
    /// How stale the last beacon is now, and whether an indicator is lit.
    pub showing: Showing,
    /// When the last beacon arrived, if one ever has.
    ///
    /// Kept through the passes that find nothing, and through a pass whose
    /// socket broke: a beacon arrived when it arrived, whatever the passes
    /// after it find, and blanking the line would say the spacecraft had gone
    /// quiet about something it has not.
    pub at: Option<SystemTime>,
    /// What that beacon said.
    pub said: String,
    /// Whether the beacon this pass heard says tcspecial has started again
    /// since the one before it: its number went back. False on a pass that
    /// heard none.
    pub restarted: bool,
    /// Whether the last beacon's restart flag was set. Kept as `at` is.
    pub restart_flag: bool,
    /// Whether the last beacon's memory flag said the vehicle's memory is
    /// locked into RAM. Kept as `at` is; false before any beacon.
    pub memory_locked: bool,
    /// Whether the last beacon's status flag said to send QUERY_STATUS.
    /// Kept as `at` is.
    pub ask_status: bool,
    /// The configuration checksum the last beacon carried, if one has
    /// arrived. Kept as `at` is: with the flag and the stage it is what says
    /// whether a station is matched -- see [`crate::matched`].
    pub digest: Option<ConfigDigest>,
    /// What the last beacon says that this station does not agree with, if
    /// anything. Kept as `at` is: a station that disagrees is not matched,
    /// whatever the checksum says -- see [`crate::matched`].
    pub mismatch: Option<Mismatch>,
    /// Whether the spacecraft is being heard from, which is the same reading
    /// as the stage in the form a program acts on.
    pub contact: Contact,
    /// What is worth saying on a console about this pass, in order.
    ///
    /// Here rather than printed, so that a window may show them, a test may
    /// read them and a program with no console may ignore them -- and so that
    /// two ground stations watching one spacecraft say the same words about
    /// the same thing. Empty on almost every pass: these are the things that
    /// have changed.
    ///
    /// News, which a console says when asked to talk: beacons that did not
    /// arrive, a restart, a configuration that differs or agrees again.
    pub remarks: Vec<String>,
    /// What is wrong, which a console says whether or not it was asked to
    /// talk: a beacon from somewhere the configuration does not say they
    /// come from, which is the one thing that explains an indicator going red
    /// while the spacecraft is beaconing, and which nothing in the window
    /// says.
    pub warnings: Vec<String>,
}

/// What a ground station has heard on its beacon link: the last beacon,
/// how stale it is, and what each new datagram says about the ones before.
///
/// No socket: [`Beacons`] reads one and hands what arrives here, and so can
/// a station whose beacons reach it some other way -- through Yamcs, or
/// from Python, which reads its own socket. Every time is given, so that
/// what is said of a datagram follows from it and the clock it was read by.
#[derive(Debug)]
pub struct Hearing {
    link: Link,
    schedule: Schedule,
    /// The digest this station computed from the configuration it read, which
    /// every beacon's digest is compared with. `None` where it could not
    /// digest its own, and then nothing is compared.
    expected: Option<ConfigDigest>,
    /// The link digest this station worked out of the configuration it
    /// read, which every beacon's is compared with: see
    /// [`Hearing::with_links`]. `None` where it has none.
    links: Option<LinkDigest>,
    /// Whether this station is run as flight, under `simulate: none`, so
    /// that a beacon saying `test` is a mismatch: see [`Hearing::flying`].
    flying: bool,
    /// When the last beacon arrived.
    at: Option<SystemTime>,
    /// The last pass, which the next is made in: its message, remarks and
    /// warnings keep their room from one pass to the next, so that a pass
    /// allocates nothing but the remark or warning it makes, on the pass
    /// where something changed.
    last: Pass,
    /// The number of the last beacon, so the next can say what happened in
    /// between.
    count: Option<u32>,
    /// Whether the last beacon announced a different configuration, so that
    /// the change is remarked on and the state is not.
    differed: bool,
    /// The last place a datagram came from that was not where beacons come
    /// from, so that one sending steadily is warned of once and not on every
    /// datagram, which would bury everything else on the console. A stranger
    /// at another address is warned of again.
    stranger: Option<SocketAddr>,
}

/// A ground station's beacon socket and what it has heard.
///
/// The loop is the caller's: a window runs it on a thread of its own and a
/// program with no window runs it where it stands. What a pass does is in
/// [`Beacons::pass`], which waits no longer than the next change of what is
/// shown; what it hears is kept by a [`Hearing`].
pub struct Beacons {
    socket: UdpSocket,
    /// What has been heard.
    hearing: Hearing,
    /// The socket every [`Waker`] is a copy of, aimed at this one, and where
    /// what it sends comes from: a datagram from there is a wakeup and not
    /// a stranger's.
    wake: UdpSocket,
    wake_from: SocketAddr,
}

/// What ends a pass early, from another thread.
///
/// A pass waits for a beacon, and before the first one -- or after the last
/// stage of the schedule, which does not end -- it has nothing else to wait
/// for, so a thread running the loop could not be stopped and joined until
/// the spacecraft spoke. A wakeup is an empty datagram from a socket of the
/// watch's own, sent to the watch: the pass it ends finds nothing, and the
/// thread then sees whatever it was woken to see. Kept apart from
/// [`Beacons`] because the thread waking it is not the one in the pass.
#[derive(Debug)]
pub struct Waker {
    socket: UdpSocket,
}

impl Waker {
    /// End the pass the watch is in, or the next one if it is in none.
    ///
    /// # Errors
    ///
    /// The `io::Error` from sending the wakeup.
    pub fn wake(&self) -> io::Result<()> {
        self.socket.send(&[]).map(|_| ())
    }
}

/// Listens for a configuration's beacons, wherever they arrive: at the
/// socket its beacon link states, or, for one that answers over a software
/// bus, from this process's peer of the bus, under `beacon.tlm_msgid`.
///
/// # Arguments
///
/// * `graph`    - The configuration's graph.
/// * `schedule` - The stages the last beacon ages through.
/// * `expected` - This station's own configuration digest, which every
///                beacon's is compared with, or `None` for none.
///
/// # Returns
///
/// The watch, or `None` for a configuration with no `tcspecial` section,
/// which sends no beacons.
///
/// # Errors
///
/// What is wrong with the `tcspecial` section, or what cannot be bound.
pub fn open(
    graph: &tcsprotocol::graph::Graph,
    schedule: Schedule,
    expected: Option<ConfigDigest>,
) -> Result<Option<Beacons>, String> {
    let cannot = |e: io::Error| format!("beacons cannot be received: {e}");
    // This station's own link digest, compared with every beacon's where it
    // can be worked out: where it cannot, the configuration's links do not
    // work out, which its check says, and nothing is compared.
    let links = tcsprotocol::graph::link_table::digest_of(graph).ok();
    let compared = |beacons: Beacons| match links {
        Some(links) => beacons.with_links(links),
        None => beacons,
    };
    if let Some(link) = tcsprotocol::graph::parameters::beacon_of(graph)? {
        return Beacons::listening(link, schedule, expected)
            .map(|beacons| Some(compared(beacons)))
            .map_err(cannot);
    }
    let Some(bus) = crate::bus::bus_of(graph)? else {
        return Ok(None);
    };
    let Some(ground) = crate::bus::Ground::of(graph)? else {
        return Ok(None);
    };
    let socket = ground.receiving(bus.beacon_msgid)?;
    let at = |addr: SocketAddr| tcsprotocol::HostPort {
        address: addr.ip().to_string(),
        port: addr.port(),
    };
    let link = Link {
        send: at(ground.delivering()),
        recv: at(socket.local_addr().map_err(cannot)?),
    };
    Beacons::on(socket, link, schedule, expected)
        .map(|beacons| Some(compared(beacons)))
        .map_err(cannot)
}

impl Beacons {
    /// Bind where the configuration says beacons are received.
    ///
    /// Plain UDP from one named place to one other. It was a bind to a port on
    /// every interface followed by a join to a multicast group on a named one:
    /// that bought any number of ground stations hearing one beacon, and cost
    /// an address that was nobody's and an interface attribute whose being
    /// wrong lost every beacon in silence.
    ///
    /// # Arguments
    ///
    /// * `link`     - Where beacons are received, and where they come from.
    /// * `schedule` - The stages the last beacon ages through.
    /// * `expected` - This station's own configuration digest, which every
    ///                beacon's is compared with, or `None` for none.
    ///
    /// # Returns
    ///
    /// The socket and what it has heard, which is nothing yet.
    ///
    /// # Errors
    ///
    /// The `io::Error` from binding the link's receiving address.
    pub fn listening(
        link: Link,
        schedule: Schedule,
        expected: Option<ConfigDigest>,
    ) -> io::Result<Beacons> {
        let socket = UdpSocket::bind(link.recv.to_string())?;
        Beacons::on(socket, link, schedule, expected)
    }

    /// Listens on a socket already bound, where `link.recv` is.
    ///
    /// For a configuration that answers over a software bus, whose beacons
    /// the bus's peer sends to a socket it made: see [`open`].
    ///
    /// # Arguments
    ///
    /// * `socket`   - The socket, bound where `link.recv` says.
    /// * `link`     - Where beacons are received, and where they come from.
    /// * `schedule` - The stages the last beacon ages through.
    /// * `expected` - This station's own configuration digest, which every
    ///                beacon's is compared with, or `None` for none.
    ///
    /// # Returns
    ///
    /// The watch, which has heard nothing yet.
    ///
    /// # Errors
    ///
    /// The `io::Error` from making the socket that wakes it.
    pub fn on(
        socket: UdpSocket,
        link: Link,
        schedule: Schedule,
        expected: Option<ConfigDigest>,
    ) -> io::Result<Beacons> {
        // Aimed at the address the watch is bound to, which is loopback
        // where it is bound to every interface: there is no sending to the
        // unspecified address.
        let mut at = socket.local_addr()?;
        if at.ip().is_unspecified() {
            at.set_ip(match at.ip() {
                IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
                IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
            });
        }
        let wake = UdpSocket::bind(SocketAddr::new(at.ip(), 0))?;
        wake.connect(at)?;
        let wake_from = wake.local_addr()?;
        Ok(Beacons {
            socket,
            hearing: Hearing::new(link, schedule, expected),
            wake,
            wake_from,
        })
    }

    /// Compares every beacon's link digest with this station's own:
    /// [`Hearing::with_links`].
    ///
    /// # Arguments
    ///
    /// * `links` - This station's link digest.
    ///
    /// # Returns
    ///
    /// These beacons, comparing it.
    pub fn with_links(mut self, links: LinkDigest) -> Beacons {
        self.hearing = self.hearing.with_links(links);
        self
    }

    /// Holds every beacon to flight code: [`Hearing::flying`].
    ///
    /// # Returns
    ///
    /// These beacons, holding them to it.
    pub fn flying(mut self) -> Beacons {
        self.hearing = self.hearing.flying();
        self
    }
    /// What wakes this watch from another thread: see [`Waker`].
    ///
    /// # Errors
    ///
    /// The `io::Error` from copying the socket a waker sends from.
    pub fn waker(&self) -> io::Result<Waker> {
        Ok(Waker {
            socket: self.wake.try_clone()?,
        })
    }

    /// Where this is listening and where it expects beacons from.
    pub fn link(&self) -> &Link {
        &self.hearing.link
    }

    /// The stages it ages the last beacon through.
    pub fn schedule(&self) -> &Schedule {
        &self.hearing.schedule
    }

    /// Wait for a beacon, or for the moment what is shown would change.
    ///
    /// One pass of the loop. It returns on a datagram, on the socket's
    /// timeout -- which is [`Showing::until`], so that an indicator blinks
    /// whether or not anything arrives -- on a [`Waker`]'s wakeup, which is
    /// [`Arrived::Nothing`], or on a failure of the socket, which is
    /// reported as [`Arrived::Broken`] and says nothing about the
    /// spacecraft.
    ///
    /// # Returns
    ///
    /// What the pass found and what to show. The pass is the watcher's,
    /// kept from one pass to the next and made again in its place; a caller
    /// that wants one to keep clones it.
    pub fn pass(&mut self) -> &Pass {
        self.hearing.begin();
        let waiting = self.hearing.waiting(SystemTime::now());
        // A failure to set the timeout is treated as the socket having
        // failed, which is what it is: the alternative is a pass that waits
        // for ever on a socket the operating system has refused to time out.
        if self.socket.set_read_timeout(waiting.until).is_err() {
            return self.hearing.after(Arrived::Broken, SystemTime::now());
        }

        let mut buffer = [0u8; 65535];
        match self.socket.recv_from(&mut buffer) {
            // A wakeup, which ends the pass and is nothing heard.
            Ok((_, from)) if from == self.wake_from => {
                self.hearing.after(Arrived::Nothing, SystemTime::now())
            }
            // Lost to a bit error, where a test asks the link to lose
            // packets: see crate::loss. Only what came from where beacons
            // come from can be lost; a stranger is warned of all the same.
            Ok((size, from))
                if came_from(&self.hearing.link.send, &from)
                    && crate::loss::lost(size) =>
            {
                self.hearing.after(Arrived::Nothing, SystemTime::now())
            }
            Ok((size, from)) => {
                self.hearing.heard(&buffer[..size], from, SystemTime::now())
            }
            Err(ref e)
                if e.kind() == io::ErrorKind::WouldBlock
                    || e.kind() == io::ErrorKind::TimedOut =>
            {
                self.hearing.after(Arrived::Nothing, SystemTime::now())
            }
            Err(_) => self.hearing.after(Arrived::Broken, SystemTime::now()),
        }
    }
}

impl Hearing {
    /// Hears nothing yet, on a link, aging its last beacon through a
    /// schedule.
    ///
    /// # Arguments
    ///
    /// * `link`     - Where beacons are received, and where they come from.
    /// * `schedule` - The stages the last beacon ages through.
    /// * `expected` - This station's configuration digest, which each
    ///                beacon's is compared with; `None` to compare nothing.
    ///
    /// # Returns
    ///
    /// The hearing, with nothing heard.
    pub fn new(
        link: Link,
        schedule: Schedule,
        expected: Option<ConfigDigest>,
    ) -> Hearing {
        let mut said = String::with_capacity(SAID_BYTES);
        said.push_str(NO_BEACON_MESSAGE);
        let last = Pass {
            arrived: Arrived::Nothing,
            showing: Showing::UNHEARD,
            at: None,
            said,
            restarted: false,
            restart_flag: false,
            memory_locked: false,
            ask_status: false,
            digest: None,
            mismatch: None,
            contact: Contact::Lost,
            remarks: Vec::with_capacity(REMARKS_AT_ONCE),
            warnings: Vec::with_capacity(REMARKS_AT_ONCE),
        };
        Hearing {
            link,
            schedule,
            expected,
            links: None,
            flying: false,
            at: None,
            last,
            count: None,
            differed: false,
            stranger: None,
        }
    }

    /// Compares every beacon's link digest with this station's own, the
    /// digest of what it worked out of the configuration it read: a beacon
    /// whose digest differs is a [`Mismatch::Links`].
    ///
    /// # Arguments
    ///
    /// * `links` - This station's link digest.
    ///
    /// # Returns
    ///
    /// This hearing, comparing it.
    pub fn with_links(mut self, links: LinkDigest) -> Hearing {
        self.links = Some(links);
        self
    }

    /// Holds every beacon to flight code: this station is run as flight,
    /// under `simulate: none`, and a beacon saying `test` is a
    /// [`Mismatch::TestCode`]. Only said: commands go on being sent.
    ///
    /// # Returns
    ///
    /// This hearing, holding them to it.
    pub fn flying(mut self) -> Hearing {
        self.flying = true;
        self
    }

    /// Where beacons are received, and where they come from.
    ///
    /// # Returns
    ///
    /// The link.
    pub fn link(&self) -> &Link {
        &self.link
    }

    /// The stages the last beacon ages through.
    ///
    /// # Returns
    ///
    /// The schedule.
    pub fn schedule(&self) -> &Schedule {
        &self.schedule
    }

    /// Starts a pass: what the last one remarked, warned of and found
    /// restarted is not this one's.
    pub fn begin(&mut self) {
        self.last.remarks.clear();
        self.last.warnings.clear();
        self.last.restarted = false;
    }

    /// What is shown now, and how long until it changes by itself: how
    /// long a pass may wait.
    ///
    /// # Arguments
    ///
    /// * `now` - The time now.
    ///
    /// # Returns
    ///
    /// What the last beacon's age shows.
    pub fn waiting(&self, now: SystemTime) -> Showing {
        self.schedule.after(self.at, now)
    }

    /// Folds in one datagram, which arrived from `from` at `now`.
    ///
    /// A datagram from anywhere but where the configuration says beacons
    /// come from is ignored, with a warning the first time.
    ///
    /// # Arguments
    ///
    /// * `datagram` - What arrived.
    /// * `from`     - Where it came from.
    /// * `now`      - When it arrived.
    ///
    /// # Returns
    ///
    /// The pass it makes.
    pub fn heard(
        &mut self,
        datagram: &[u8],
        from: SocketAddr,
        now: SystemTime,
    ) -> &Pass {
        // Only from where the configuration says beacons come from. A
        // datagram from anywhere else at this address is somebody else's
        // traffic, and treating it as a beacon would be reporting the
        // spacecraft alive on the word of whoever sent it.
        if !came_from(&self.link.send, &from) {
            if self.stranger != Some(from) {
                self.last
                    .warnings
                    .push(stranger_warning(from, &self.link.send));
                self.stranger = Some(from);
            }
            return self.after(Arrived::Nothing, now);
        }
        // Written over what the last beacon said: this one is what a beacon
        // says now.
        let heard = read_into(
            datagram,
            self.expected,
            self.links,
            self.flying,
            &mut self.last.said,
        );
        let remarks = &mut self.last.remarks;

        // A configuration that differs is the one thing a beacon can say
        // that makes every panel suspect, so it is remarked on when it
        // starts and when it stops -- and not on every beacon in between,
        // which would bury it. Each remark allocates, on the pass where it
        // is made.
        if heard.mismatch.is_some() != self.differed {
            match heard.mismatch {
                Some(mismatch) => remarks.push(mismatch.said()),
                None => remarks.push(AGREES_AGAIN.to_string()),
            }
            self.differed = heard.mismatch.is_some();
        }

        if let Some(beacon) = heard.beacon {
            let now_count = beacon.sequence;
            let last = self.count;
            let kind = counted(last, now_count);
            match kind {
                Counted::Missed(missed) => remarks.push(format!(
                    "{missed} beacon{} did not arrive: #{now_count} came \
                     after #{}",
                    if missed == 1 { "" } else { "s" },
                    last.unwrap_or(0)
                )),
                Counted::Restarted => remarks.push(restarted(now_count)),
                // The radio's doing, not the spacecraft's: what is known is
                // what the first of the two said, and it is not said again.
                Counted::Repeated => {
                    return self.after(Arrived::Beacon, now);
                }
                Counted::First | Counted::Next => {}
            }
            self.count = Some(now_count);
            self.last.restarted = kind == Counted::Restarted;
            self.last.restart_flag = beacon.restart_flag;
            self.last.memory_locked = beacon.memory_locked;
            self.last.ask_status = beacon.ask_status;
            self.last.digest = Some(beacon.digest);
            self.last.mismatch = heard.mismatch;
        }

        self.after(Arrived::Beacon, now)
    }

    /// Folds what a pass found into what is known, and says what to show.
    ///
    /// A pass that found nothing still has the beacon before it to show.
    ///
    /// # Arguments
    ///
    /// * `arrived` - What the pass found.
    /// * `now`     - The time now.
    ///
    /// # Returns
    ///
    /// The pass.
    pub fn after(&mut self, arrived: Arrived, now: SystemTime) -> &Pass {
        if arrived == Arrived::Beacon {
            self.at = Some(now);
        }

        // A broken socket is not an age: the station has stopped listening,
        // which is nothing the spacecraft did, so what is shown is that
        // nothing is known rather than a beacon growing stale.
        let showing = match arrived {
            Arrived::Broken => Showing::UNHEARD,
            _ => self.schedule.after(self.at, now),
        };

        self.last.arrived = arrived;
        self.last.showing = showing;
        self.last.at = self.at;
        // From the same reading of the same beacon as the stage, and from
        // the beacon rather than from the socket: a station whose socket
        // failed knows nothing new about the spacecraft, so what it last
        // heard still decides whether it is in contact.
        self.last.contact = self.schedule.contact_at(self.at, now);
        &self.last
    }
}

fn restarted(now: u32) -> String {
    format!("the beacons start again at #{now}, so tcspecial has restarted")
}

/// What to say of a datagram from `from` on the beacon link, which beacons
/// come to from `send` and nowhere else: one sentence, the same in every
/// station and in the Python, saying what was ignored and why.
fn stranger_warning(from: SocketAddr, send: &tcsprotocol::HostPort) -> String {
    format!(
        "a beacon came from {from} and not from {send}, which is where the \
         configuration says they come from -- ignored"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each stage has its own word, the first being Unheard and the last
    /// Waiting.
    #[test]
    fn each_stage_is_called_what_it_is() {
        let said: Vec<&str> =
            [Stage::Unheard, Stage::Heard, Stage::Aging, Stage::Waiting]
                .iter()
                .map(|stage| stage.label())
                .collect();
        assert_eq!(said, ["Unheard", "Heard", "Aging", "Waiting"]);
    }
    use tcsprotocol::{CommandStatus, HostPort, PingTelemetry, Telemetry};

    /// Makes a schedule with one stage of contact and one without, so that a
    /// test can tell a fresh beacon from a stale one.
    ///
    /// # Returns
    ///
    /// Four seconds heard, then waiting for ever, neither blinking.
    fn schedule() -> Schedule {
        Schedule::of(vec![
            Step {
                holds: Duration::from_secs(4),
                stage: Stage::Heard,
                blink: None,
            },
            Step {
                holds: Duration::MAX,
                stage: Stage::Waiting,
                blink: None,
            },
        ])
    }

    /// Contact is held while the stage is one of contact, and lost after.
    ///
    /// This is what the panels act on: a handler's status is the answer to a
    /// command, and the ground may go on showing it only while it is still
    /// hearing from the spacecraft. The stages an operator reads age through
    /// several looks; what a program needs out of that is the one question of
    /// whether anything is being heard.
    #[test]
    fn contact_is_held_while_the_stage_is_one_of_contact() {
        let schedule = schedule();
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let last = Some(at);

        // Four seconds of it, so contact is held through them and lost after.
        // The instant it arrived counts: a beacon just received is the
        // strongest contact there is.
        assert_eq!(schedule.contact_at(last, at), Contact::Made);
        assert_eq!(
            schedule.contact_at(last, at + Duration::from_millis(3_999)),
            Contact::Made
        );
        assert_eq!(
            schedule.contact_at(last, at + Duration::from_millis(4_001)),
            Contact::Lost,
            "the beacons have stopped, so the spacecraft is not being heard \
             from"
        );

        // Nothing heard at all is the same position as having stopped
        // hearing: the ground knows nothing either way.
        assert_eq!(schedule.contact_at(None, at), Contact::Lost);

        // A beacon in the future is a clock that moved, which is treated as
        // never having heard anything: an elapsed time that cannot be worked
        // out is not a reason to claim contact.
        assert_eq!(
            schedule.contact_at(Some(at + Duration::from_secs(60)), at),
            Contact::Lost
        );
    }

    /// A blinking stage of contact is still contact, and only the leading run
    /// of stages counts.
    ///
    /// The standard schedule holds the heard stage steady for two intervals
    /// and then blinks it for two more: a blinking indicator says beacons are
    /// arriving and aging, not that they have stopped. The schedule here is
    /// shaped the same way, with figures of its own. The run stops at the
    /// first stage that is not one of contact, whatever comes after it.
    #[test]
    fn a_blinking_stage_of_contact_is_still_contact() {
        let schedule = Schedule::of(vec![
            Step {
                holds: Duration::from_secs(4),
                stage: Stage::Heard,
                blink: None,
            },
            Step {
                holds: Duration::from_secs(4),
                stage: Stage::Heard,
                blink: Some(Blink {
                    on: Duration::from_secs(1),
                    off: Duration::from_secs(1),
                }),
            },
            Step {
                holds: Duration::from_secs(6),
                stage: Stage::Waiting,
                blink: None,
            },
            // A stage of contact again, which is not reached: the run ended
            // above.
            Step {
                holds: Duration::MAX,
                stage: Stage::Heard,
                blink: None,
            },
        ]);

        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let last = Some(at);

        assert_eq!(schedule.while_in_contact(), Duration::from_secs(8));
        assert_eq!(
            schedule.contact_at(last, at + Duration::from_millis(7_999)),
            Contact::Made,
            "it is still blinking at a stage of contact"
        );
        assert_eq!(
            schedule.contact_at(last, at + Duration::from_millis(8_001)),
            Contact::Lost
        );
        assert_eq!(
            schedule.contact_at(last, at + Duration::from_secs(20)),
            Contact::Lost,
            "a later stage of contact is not a run of it"
        );
    }

    /// A blinking stage is lit and dark in turn, and says when it next
    /// changes.
    ///
    /// The second half is what a socket's read timeout is set to: an
    /// indicator that blinks has to be woken up to blink, so a pass that
    /// found nothing must still be told when the next thing happens.
    #[test]
    fn a_blinking_stage_says_when_it_next_changes() {
        let schedule = Schedule::of(vec![
            Step {
                holds: Duration::from_secs(2),
                stage: Stage::Heard,
                blink: None,
            },
            Step {
                holds: Duration::MAX,
                stage: Stage::Waiting,
                blink: Some(Blink {
                    on: Duration::from_millis(500),
                    off: Duration::from_millis(500),
                }),
            },
        ]);

        // Steady to begin with, and the wait is until it stops being steady.
        let fresh = schedule.at(Duration::ZERO);
        assert_eq!(fresh.stage, Stage::Heard);
        assert!(fresh.lit);
        assert_eq!(fresh.until, Some(Duration::from_secs(2)));

        // Into the blinking stage: lit for the first half of the cycle, dark
        // for the second, and each says how long is left of it.
        let lit = schedule.at(Duration::from_millis(2_100));
        assert_eq!(lit.stage, Stage::Waiting);
        assert!(lit.lit);
        assert_eq!(lit.until, Some(Duration::from_millis(400)));

        let dark = schedule.at(Duration::from_millis(2_600));
        assert!(!dark.lit, "the second half of the cycle is dark");
        assert_eq!(dark.until, Some(Duration::from_millis(400)));

        // And it goes on blinking however old the beacon is, because an
        // indicator that stopped changing is one an operator stops reading.
        let old = schedule.at(Duration::from_secs(3_600));
        assert_eq!(old.stage, Stage::Waiting);
        assert!(old.until.is_some());
    }

    /// The standard schedule is what the figures in it are for.
    ///
    /// Read against a beacon interval of five seconds: up to three may be
    /// missed without the stage saying anything alarming, because a lost
    /// datagram or two is a network and not a spacecraft.
    #[test]
    fn the_standard_schedule_holds_contact_through_one_missed_beacon() {
        let schedule = Schedule::standard();

        assert_eq!(schedule.at(Duration::ZERO).stage, Stage::Heard);
        assert_eq!(
            schedule.at(Duration::from_secs(6)).stage,
            Stage::Heard,
            "one beacon missed at five seconds is still being heard from"
        );
        assert_eq!(schedule.while_in_contact(), Duration::from_secs(20));
        assert_eq!(
            schedule.at(Duration::from_secs(19)).stage,
            Stage::Heard,
            "three beacons missed is still being heard from"
        );
        assert_eq!(schedule.at(Duration::from_secs(21)).stage, Stage::Aging);
        assert_eq!(schedule.at(Duration::from_secs(39)).stage, Stage::Aging);
        assert_eq!(schedule.at(Duration::from_secs(41)).stage, Stage::Waiting);
        assert_eq!(
            schedule.at(Duration::from_secs(86_400)).stage,
            Stage::Waiting,
            "the last stage never ends"
        );
    }

    /// A schedule is in intervals: the standard one is the schedule for five
    /// seconds, one for ten seconds holds each stage twice as long, and the
    /// blink is the same at both. Nought is no interval, and gets the
    /// standard schedule.
    #[test]
    fn a_schedule_scales_with_the_beacon_interval() {
        let holds = |schedule: &Schedule| -> Vec<Duration> {
            schedule.steps.iter().map(|step| step.holds).collect()
        };
        let blinks = |schedule: &Schedule| -> Vec<Option<Blink>> {
            schedule.steps.iter().map(|step| step.blink).collect()
        };
        let standard = Schedule::standard();
        let five = Schedule::for_interval(Duration::from_secs(5));
        let ten = Schedule::for_interval(Duration::from_secs(10));

        assert_eq!(holds(&five), holds(&standard));
        assert_eq!(
            holds(&ten),
            vec![
                Duration::from_secs(20),
                Duration::from_secs(20),
                Duration::from_secs(40),
                Duration::MAX
            ]
        );
        assert_eq!(blinks(&ten), blinks(&standard));
        assert_eq!(ten.while_in_contact(), Duration::from_secs(40));
        assert_eq!(ten.at(Duration::from_secs(39)).stage, Stage::Heard);
        assert_eq!(ten.at(Duration::from_secs(41)).stage, Stage::Aging);
        assert_eq!(ten.at(Duration::from_secs(81)).stage, Stage::Waiting);

        // Fractions of a second are kept, not rounded to one.
        let quarter = Schedule::for_interval(Duration::from_millis(250));
        assert_eq!(quarter.steps[0].holds, Duration::from_millis(500));

        // An interval too long to multiply holds as long as a step can.
        let longest = Schedule::for_interval(Duration::MAX);
        assert_eq!(longest.steps[0].holds, Duration::MAX);

        assert_eq!(
            holds(&Schedule::for_interval(Duration::ZERO)),
            holds(&standard)
        );
    }

    /// What the indicator shows is decided by the number of beacons missed
    /// and nothing else: at every interval, a moment either side of each
    /// threshold falls on the side the count says.
    #[test]
    fn the_stage_is_the_number_of_beacons_missed() {
        let stage_for = |missed: u128| match missed {
            n if n >= u128::from(WAITING_AFTER_MISSED) => {
                (Stage::Waiting, true)
            }
            n if n >= u128::from(AGING_AFTER_MISSED) => (Stage::Aging, true),
            n if n >= u128::from(BLINKING_AFTER_MISSED) => (Stage::Heard, true),
            _ => (Stage::Heard, false),
        };
        for interval in [
            Duration::from_millis(250),
            Duration::from_secs(5),
            Duration::from_secs(60),
        ] {
            let schedule = Schedule::for_interval(interval);
            for count in 0..12u32 {
                for elapsed in [
                    interval * count,
                    interval * count + interval / 2,
                    (interval * (count + 1))
                        .saturating_sub(Duration::from_nanos(1)),
                ] {
                    let showing = schedule.at(elapsed);
                    let (stage, blinks) = stage_for(missed(elapsed, interval));
                    assert_eq!(
                        showing.stage, stage,
                        "{elapsed:?} at {interval:?}"
                    );
                    // A blinking step's indicator is dark for half of every
                    // second, which a steady one never is.
                    if !blinks {
                        assert!(showing.lit, "{elapsed:?} at {interval:?}");
                    }
                }
            }
        }
        assert_eq!(missed(Duration::from_secs(9), Duration::from_secs(5)), 1);
        assert_eq!(missed(Duration::from_secs(10), Duration::from_secs(5)), 2);
        assert_eq!(missed(Duration::from_secs(10), Duration::ZERO), 0);
    }

    /// A station run as flight hears a beacon saying `test` as a mismatch,
    /// and one saying `flight` as none; a station that is not run as
    /// flight hears neither as one.
    #[test]
    fn a_flight_station_hearing_test_code_says_so() {
        let digest = ConfigDigest([0xab; 32]);
        let version = ConfigVersion::of_this_build();
        let test = Beacon::new(1, version, digest, links());
        let flight = test.flight_check(FlightCheck::Flight);
        let ours = Some(links());

        let mismatch = Mismatch::of(&test, Some(digest), ours, true);
        assert_eq!(mismatch, Some(Mismatch::TestCode));
        let said = mismatch.expect("test code").said();
        assert!(said.starts_with("TEST CODE"), "{said}");
        assert!(said.contains("simulate: none"), "{said}");
        assert_eq!(Mismatch::of(&flight, Some(digest), ours, true), None);
        assert_eq!(Mismatch::of(&test, Some(digest), ours, false), None);

        // A configuration that differs is said before test code: it is
        // the likelier reason for the rest.
        let elsewhere = Beacon {
            digest: ConfigDigest([0xcd; 32]),
            ..test
        };
        assert!(matches!(
            Mismatch::of(&elsewhere, Some(digest), ours, true),
            Some(Mismatch::Configuration(..))
        ));
    }

    /// The link digest the tests' beacons carry.
    fn links() -> LinkDigest {
        LinkDigest([0x6b; 32])
    }

    /// A beacon whose link digest is not the station's says so, naming
    /// both, as one whose interface is not this build's does; and a station
    /// that hears either is not matched, whatever the checksum says.
    #[test]
    fn a_beacon_that_worked_its_links_out_otherwise_says_so() {
        let digest = ConfigDigest([0xab; 32]);
        let ours = links();
        let theirs = LinkDigest([0x7c; 32]);
        let version = ConfigVersion::of_this_build();
        let beacon = Beacon::new(1, version, digest, theirs);

        let mismatch = Mismatch::of(&beacon, Some(digest), Some(ours), false);
        assert_eq!(mismatch, Some(Mismatch::Links(theirs, ours)));
        let said = mismatch.expect("they differ").said();
        assert!(said.starts_with("LINKS DIFFER"), "{said}");
        assert!(said.contains(&theirs.to_string()), "{said}");
        assert!(said.contains(&ours.to_string()), "{said}");
        assert_eq!(
            Mismatch::of(&beacon, Some(digest), Some(theirs), false),
            None
        );
        // With no link digest of its own, a station compares none.
        assert_eq!(Mismatch::of(&beacon, Some(digest), None, false), None);

        let other = InterfaceDigest([0x11; 16]);
        let speaks = Beacon {
            interface: other,
            ..beacon
        };
        let said = Mismatch::of(&speaks, Some(digest), Some(theirs), false)
            .expect("the interface differs")
            .said();
        assert!(said.starts_with("INTERFACE DIFFERS"), "{said}");
        assert!(said.contains(&other.to_string()), "{said}");
        // And it is compared by a station that has nothing else to compare.
        assert!(hear(&speaks.to_bytes(), None)
            .message
            .starts_with("INTERFACE DIFFERS"));

        // A configuration that differs is said first: it is the likelier
        // reason for the rest.
        let elsewhere = Beacon {
            digest: ConfigDigest([0xcd; 32]),
            ..speaks
        };
        assert!(matches!(
            Mismatch::of(&elsewhere, Some(digest), Some(ours), false),
            Some(Mismatch::Configuration(..))
        ));
    }

    /// The digest tcspecial sent is compared with the one this station
    /// computed: the same says nothing, and a different one says both.
    #[test]
    fn a_beacon_announcing_another_configuration_says_so() {
        let ours = ConfigDigest([0xab; 32]);
        let theirs = ConfigDigest([0xcd; 32]);
        assert_eq!(differs(ours, ours), None);
        let said = differs(theirs, ours).expect("they differ");
        assert!(said.contains(&theirs.to_string()), "{said}");
        assert!(said.contains(&ours.to_string()), "{said}");

        let version = ConfigVersion::of_this_build();
        let datagram = Beacon::new(1, version, theirs, links()).to_bytes();

        let heard = hear(&datagram, Some(ours));
        assert!(heard.differs.is_some());
        assert!(
            heard.message.starts_with("CONFIGURATION DIFFERS"),
            "{}",
            heard.message
        );

        let heard = hear(&datagram, Some(theirs));
        assert_eq!(heard.differs, None);
        assert!(!heard.message.contains("DIFFERS"), "{}", heard.message);

        // And with nothing to compare against, nothing is said.
        assert_eq!(hear(&datagram, None).differs, None);
    }

    /// A beacon's own words are what the line shows: the build flying and the
    /// configuration it read.
    #[test]
    fn a_beacon_is_shown_by_what_it_said() {
        let version = ConfigVersion {
            major: 1,
            minor: 2,
            patch: 3,
        };
        let digest = ConfigDigest([0xab; 32]);
        let datagram = Beacon::new(3, version, digest, links())
            .memory_locked(true)
            .to_bytes();

        // Each labelled, the version three decimal parts, and the digest hex
        // with nothing between the bytes. No configuration version: a
        // configuration states none.
        let read = format!("tcspecial v1.2.3 sha256 {}", "ab".repeat(32));
        assert_eq!(message_of(&datagram), format!("{read}, TEST"));

        // And the answer to a CONNECT is written by the same function, so the
        // two lines cannot come to disagree about how to say it.
        assert_eq!(what_it_read(version, digest), read);

        // A beacon from flight code says so, and is heard as flight.
        let flight = Beacon::new(3, version, digest, links())
            .flight_check(FlightCheck::Flight)
            .memory_locked(true)
            .to_bytes();
        assert_eq!(message_of(&flight), format!("{read}, FLIGHT"));
        assert!(hear(&flight, None).flight);
        assert!(!hear(&datagram, None).flight);
        let read = format!("{read}, TEST");

        // A beacon from a vehicle whose memory is not locked says so, and
        // so does one whose status flag says to ask; neither is said of a
        // beacon that says neither.
        let unlocked = Beacon::new(3, version, digest, links()).to_bytes();
        assert_eq!(message_of(&unlocked), format!("{read}, MEMORY NOT LOCKED"));
        assert!(!hear(&unlocked, None).memory_locked);
        assert!(hear(&datagram, None).memory_locked);
        let asking = Beacon::new(3, version, digest, links())
            .memory_locked(true)
            .ask_status(true)
            .to_bytes();
        assert_eq!(message_of(&asking), format!("{read}, ASK STATUS"));
        assert!(hear(&asking, None).ask_status);
        assert!(!hear(&datagram, None).ask_status);

        // A beacon sent with the restart flag set says so.
        let flagged = Beacon::new(4, version, digest, links())
            .memory_locked(true)
            .restart_flag(true)
            .to_bytes();
        assert_eq!(
            message_of(&flagged),
            format!("{read}, RESTARTED, NOT YET MATCHED")
        );
        let heard = hear(&flagged, None);
        assert!(heard.restart_flag);
        assert!(!hear(&datagram, None).restart_flag);

        // The beacon's own number comes back beside the message, which is
        // what tells a beacon that was missed from one that was never sent.
        assert_eq!(hear(&datagram, None).sequence, Some(3));
        assert_eq!(
            hear(b"hello", None).sequence,
            None,
            "not a beacon, no number"
        );

        // Something else sending to this address is shown rather than hidden:
        // a green indicator beside a line that said nothing would be a window
        // reporting a beacon it had not had.
        let shown = message_of(b"hello");
        assert!(
            shown.contains("unreadable") && shown.contains("hello"),
            "{shown}"
        );

        // And a long one is cut short rather than filling the window.
        let shown = message_of(&[b'x'; 200]);
        assert!(shown.ends_with("..."), "{shown}");
        assert!(shown.len() < 60, "{shown}");

        // Telemetry that is not a beacon is shown as what arrived. Nothing
        // sends a response to this address, so this is a misconfiguration,
        // and it is said to be one rather than read as a beacon.
        let other =
            Telemetry::Ping(PingTelemetry::new(1, CommandStatus::Success));
        let datagram = other.to_bytes();
        let shown = message_of(&datagram);
        assert!(shown.contains("unreadable"), "{shown}");
        assert_eq!(hear(&datagram, None).sequence, None);
    }

    /// A beacon's number says how many did not arrive.
    ///
    /// Which is the whole of what it is for. A beacon says nothing but that
    /// the spacecraft is alive, so without a number a ground station cannot
    /// tell a beacon it missed from one the spacecraft never sent -- and
    /// those are a network to look at and a spacecraft to look at.
    #[test]
    fn a_beacons_number_says_what_happened_before_it() {
        assert_eq!(counted(None, 1), Counted::First);
        assert_eq!(
            counted(None, 4096),
            Counted::First,
            "a station may start late"
        );

        assert_eq!(counted(Some(1), 2), Counted::Next);
        assert_eq!(counted(Some(41), 42), Counted::Next);

        assert_eq!(counted(Some(5), 7), Counted::Missed(1));
        assert_eq!(counted(Some(5), 105), Counted::Missed(99));

        // A number that goes back is a sender that started again: the count
        // is the sender's, and it begins at one. The link delivers in order,
        // so it is not a beacon delayed; its #1 may have been lost.
        assert_eq!(counted(Some(99), 1), Counted::Restarted);
        assert_eq!(counted(Some(99), 3), Counted::Restarted);
        // The same number again is the radio's: delivered twice.
        assert_eq!(counted(Some(99), 99), Counted::Repeated);
        assert_eq!(counted(Some(1), 1), Counted::Repeated);

        assert_eq!(
            restarted(3),
            "the beacons start again at #3, so tcspecial has restarted"
        );
    }

    /// A beacon that has arrived is shown by the time it arrived, and one that
    /// has not is said not to have.
    ///
    /// The line was never set at all in the first window that had one: it
    /// declared the line, Rust set the indicator's colour beside it and
    /// nothing else, so it said no beacon had ever arrived for as long as the
    /// station ran. That is worse than saying nothing, because the colour next
    /// to it was green.
    #[test]
    fn a_beacon_is_shown_by_when_it_arrived() {
        assert_eq!(received_at(None), NO_TRANSFER_TIME);

        // The time of day it arrived, as every other time is shown: one
        // function formats them all.
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(3661);
        assert_eq!(received_at(Some(at)), "01:01:01");

        // A clock reading before the epoch is a clock that could not be read,
        // and shows the same placeholder as no beacon at all: the one thing it
        // must not do is panic, because a window that fell over because the
        // system clock was being set would be a worse fault than a time it
        // cannot show. Nor may it show the epoch, which it used to -- a line
        // reading 00:00:00 is a time an operator would believe.
        let before = SystemTime::UNIX_EPOCH - Duration::from_secs(1);
        assert_eq!(received_at(Some(before)), NO_TRANSFER_TIME);
    }

    /// Every pass says when the last beacon arrived, not only the pass that
    /// received one.
    ///
    /// This is what the first window was missing: the time of the last beacon
    /// has to survive the passes that find nothing, or the line would be
    /// filled in for an instant and emptied by the next timeout. A pass whose
    /// socket broke keeps it too -- the spacecraft has said nothing about
    /// having stopped, and blanking the line would say that it had.
    #[test]
    fn every_pass_says_when_the_last_beacon_arrived() {
        // A station listening on a port of its own, with no beacons coming:
        // the passes here are made by hand, so nothing is sent to it.
        let link = Link {
            send: HostPort {
                address: "127.0.0.1".to_string(),
                port: 1,
            },
            recv: HostPort {
                address: "127.0.0.1".to_string(),
                port: 0,
            },
        };
        let mut beacons = Beacons::listening(link, schedule(), None)
            .expect("a socket on a port of its own");

        // Nothing has arrived yet, so there is nothing to show and nothing is
        // being heard from.
        let nothing = beacons
            .hearing
            .after(Arrived::Nothing, SystemTime::now())
            .clone();
        assert_eq!(nothing.at, None);
        assert_eq!(nothing.showing.stage, Stage::Unheard);
        assert_eq!(nothing.said, NO_BEACON_MESSAGE);
        assert_eq!(
            nothing.contact,
            Contact::Lost,
            "a station that has heard nothing is in contact with nothing"
        );

        // A beacon: the time is the time of this pass, and the line says what
        // the beacon said.
        beacons.hearing.last.said.clear();
        beacons
            .hearing
            .last
            .said
            .push_str("tcspecial v9.9.9 sha256 abc");
        let heard = beacons
            .hearing
            .after(Arrived::Beacon, SystemTime::now())
            .clone();
        let arrival =
            heard.at.expect("a pass that received a beacon says when");
        assert_eq!(heard.said, "tcspecial v9.9.9 sha256 abc");
        assert_eq!(heard.showing.stage, Stage::Heard);
        assert_eq!(
            heard.contact,
            Contact::Made,
            "a beacon has just arrived, so the spacecraft is being heard from"
        );

        // A later pass that finds nothing keeps that time and that message:
        // the beacon did arrive when it arrived and said what it said,
        // whatever the passes after it find.
        let quiet = beacons
            .hearing
            .after(Arrived::Nothing, SystemTime::now())
            .clone();
        assert_eq!(
            quiet.at,
            Some(arrival),
            "the time of the last beacon was lost"
        );
        assert_eq!(
            quiet.said, "tcspecial v9.9.9 sha256 abc",
            "the last message was lost"
        );

        // And a broken socket says nothing about the spacecraft: the time and
        // the message stand, and what is *shown* is that nothing is known --
        // the station has stopped listening, which is not a beacon growing
        // stale.
        let broken = beacons
            .hearing
            .after(Arrived::Broken, SystemTime::now())
            .clone();
        assert_eq!(broken.at, Some(arrival));
        assert_eq!(broken.said, "tcspecial v9.9.9 sha256 abc");
        assert_eq!(broken.showing.stage, Stage::Unheard);
        assert_eq!(
            broken.contact,
            Contact::Made,
            "the socket failed, and the last beacon is what says whether the \
             spacecraft is being heard from"
        );
    }

    /// A pass before any beacon, which would wait for one for ever, ends
    /// when it is woken from another thread, and finds nothing.
    ///
    /// What lets a thread running the loop be stopped and joined. Bound to
    /// every interface, so that the wakeup has to find its way to loopback,
    /// and woken twice, so that the second wakeup is seen to be no
    /// stranger's either.
    #[test]
    fn a_pass_before_any_beacon_ends_when_it_is_woken() {
        let link = Link {
            send: HostPort {
                address: "127.0.0.1".to_string(),
                port: 9,
            },
            recv: HostPort {
                address: "0.0.0.0".to_string(),
                port: 0,
            },
        };
        let mut beacons = Beacons::listening(link, Schedule::standard(), None)
            .expect("a socket on a port of its own");
        let waker = beacons.waker().expect("a waker");

        for _ in 0..2 {
            let woken = tcsos::thread::scope(|scope| {
                let pass = scope.spawn(|| beacons.pass().clone());
                // The wakeup is a datagram, which ends the pass whether it
                // comes before the pass waits or while it does.
                waker.wake().expect("the wakeup is sent");
                pass.join().expect("the pass ended")
            });
            assert_eq!(woken.arrived, Arrived::Nothing);
            assert_eq!(woken.at, None, "a wakeup is not a beacon");
            assert!(woken.warnings.is_empty(), "{:?}", woken.warnings);
            assert!(woken.remarks.is_empty(), "{:?}", woken.remarks);
        }
    }

    /// A station that hears a beacon whose link digest is not its own is
    /// not matched, though the checksum is its own, and says so once; when
    /// the beacons agree again, it is matched, and says that.
    #[test]
    fn a_station_that_worked_its_links_out_otherwise_is_not_matched() {
        let vehicle = UdpSocket::bind("127.0.0.1:0").expect("a vehicle");
        let from = vehicle.local_addr().expect("where it sends from");
        let listening =
            UdpSocket::bind("127.0.0.1:0").expect("a port for the station");
        let recv = listening.local_addr().expect("its address");
        drop(listening);
        let link = Link {
            send: HostPort {
                address: from.ip().to_string(),
                port: from.port(),
            },
            recv: HostPort {
                address: recv.ip().to_string(),
                port: recv.port(),
            },
        };
        let digest = ConfigDigest([0xab; 32]);
        let Ok(beacons) =
            Beacons::listening(link, Schedule::standard(), Some(digest))
        else {
            // The port was taken between being chosen and being bound.
            return;
        };
        let mut beacons = beacons.with_links(links());
        let matched = crate::matched::Matched::for_configuration(digest);
        let version = ConfigVersion::of_this_build();

        let otherwise = LinkDigest([0x7c; 32]);
        vehicle
            .send_to(
                &Beacon::new(1, version, digest, otherwise).to_bytes(),
                recv,
            )
            .expect("sent");
        let pass = beacons.pass().clone();
        assert_eq!(pass.mismatch, Some(Mismatch::Links(otherwise, links())));
        assert!(pass.remarks[0].starts_with("LINKS DIFFER"), "{pass:?}");
        matched.heard(&pass);
        assert!(!matched.for_listening(), "its links are not ours");

        vehicle
            .send_to(&Beacon::new(2, version, digest, links()).to_bytes(), recv)
            .expect("sent");
        let pass = beacons.pass().clone();
        assert_eq!(pass.mismatch, None);
        assert_eq!(pass.remarks, vec![AGREES_AGAIN.to_string()]);
        matched.heard(&pass);
        assert!(matched.for_listening(), "they agree");
    }

    /// A beacon from somewhere else is not a beacon.
    ///
    /// The address it comes from is in the configuration, so a datagram from
    /// anywhere else is somebody else's traffic: reporting the spacecraft
    /// alive on the word of whoever sent it is the one thing this must not do.
    #[test]
    fn a_datagram_from_the_wrong_place_is_not_a_beacon() {
        let listening =
            UdpSocket::bind("127.0.0.1:0").expect("a port for the station");
        let recv = listening.local_addr().expect("its address");
        drop(listening);

        // The configuration says beacons come from port 9: the sender below
        // has a port of its own and is therefore not it.
        let link = Link {
            send: HostPort {
                address: "127.0.0.1".to_string(),
                port: 9,
            },
            recv: HostPort {
                address: recv.ip().to_string(),
                port: recv.port(),
            },
        };
        let mut beacons =
            match Beacons::listening(link, Schedule::standard(), None) {
                Ok(beacons) => beacons,
                // The port was taken between being chosen and being bound,
                // which is a machine being busy and not a fault in any of
                // this.
                Err(_) => return,
            };

        let stranger =
            UdpSocket::bind("127.0.0.1:0").expect("a socket for the stranger");
        let version = ConfigVersion::of_this_build();
        let datagram =
            Beacon::new(1, version, ConfigDigest([0; 32]), links()).to_bytes();
        stranger
            .send_to(&datagram, recv)
            .expect("the stranger sends");

        let pass = beacons.pass();
        assert_eq!(
            pass.arrived,
            Arrived::Nothing,
            "a datagram from the wrong address was taken for a beacon"
        );
        assert_eq!(pass.at, None, "and it must not count as contact");
        // A warning, which a console says whether or not it was asked to
        // talk, and not a remark, which it says only when asked.
        assert!(
            pass.warnings.iter().any(|said| said.contains("ignored")),
            "the pass should warn of what it ignored: {:?}",
            pass.warnings
        );
        assert!(pass.remarks.is_empty(), "{:?}", pass.remarks);

        // The same stranger again is not warned of again: one sending
        // steadily would otherwise bury everything else on the console.
        stranger
            .send_to(&datagram, recv)
            .expect("the stranger sends");
        let again = beacons.pass();
        assert_eq!(again.arrived, Arrived::Nothing);
        assert!(again.warnings.is_empty(), "{:?}", again.warnings);

        // A stranger at another address is.
        let another =
            UdpSocket::bind("127.0.0.1:0").expect("a socket for another");
        another
            .send_to(&datagram, recv)
            .expect("the other stranger sends");
        let other = beacons.pass();
        let address = another.local_addr().expect("its address").to_string();
        assert!(
            other.warnings.iter().any(|said| said.contains(&address)),
            "the other stranger should be warned of: {:?}",
            other.warnings
        );
    }
}
