//! A lander: a craft flown in two dimensions over a landscape, under
//! gravity, by thrust along each axis, burning the fuel it carries, until
//! it crashes. Set down gently on the pad, it stands there and can be flown
//! off again.
//!
//! It takes `throttle_x`, a ratio from minus one to one, and `throttle_y`, from
//! nought to one, which simulated devices the vehicle drives set: positive
//! pushes it towards positive X, to the right, or positive Y, up, and a
//! negative X the other way. There is no thrust down: its engine is on its
//! bottom, and nothing on its top pushes it down. It gives out where it is, `x`
//! and `y`, in metres, the place between its feet; how fast it is going,
//! `velocity_x` and `velocity_y`, in metres a second; the `fuel` it has left,
//! as a fraction of a full tank; two decisions, `landed`, asserted while it
//! stands on the pad, and `crashed`, asserted from a crash until it starts
//! again; and how fast it is speeding up, `acceleration_x` and
//! `acceleration_y`, in metres a second a second, gravity's included and
//! nought while it stands on the pad or has crashed.
//!
//! # The arithmetic
//!
//! Each axis's thrust is its throttle times its full thrust, and the fuel
//! flows at
//!
//! ```text
//! flow = (|Fx| + |Fy|) / (isp * 9.80665)
//! ```
//!
//! so that its mass, the dry mass and the fuel left, falls as it flies, and
//! the same push accelerates it more as the tank empties. With the throttles
//! held, each axis is the rocket equation of [`super::body`], with gravity
//! on Y alone. When the tank is empty there is no thrust.
//!
//! # The landscape
//!
//! The display is the world: `width` by `height`, from nought at the lower
//! left. The `ground` is a line of points from the left edge to the right,
//! each further right than the last and no steeper between them than 70
//! degrees, none below nought nor higher than 60% of the height. Two of its
//! points, one after the other and level, are the `pad`: at least as wide
//! as the lander, its middle within the middle half of the width, and no
//! higher than a fifth of the height.
//!
//! A lander may state a `chimney`, a height: a chimney as wide as the pad
//! stands on it, its walls straight up from the pad's ends, and its top is
//! the pad instead. The landscape's rules are kept by the ground and the
//! pad as stated; the chimney is built onto them as they are read, its
//! walls each a millimetre's run of the ground, so that the ground's
//! points still run from left to right. Its top is no higher than 60% of
//! the height, as the ground is not.
//!
//! # Touchdown
//!
//! The lander's `outline`, a set of lines about the place between its feet,
//! is what meets the ground. The moment any of it first meets the ground, the
//! lander has landed, if all of it is above the pad, it meets nothing but
//! the pad, and it is going no faster than `landing_speed` down and
//! `landing_drift` sideways; it has crashed, otherwise. Leaving the display
//! is not coming down: the lander flies on out of sight, and has crashed
//! only if it drops below the display's bottom line, which goes on
//! indefinitely beyond its edges.
//!
//! Landed, it stands still on the pad, its engines burning fuel as its
//! throttles say, until thrust up greater than its weight lifts it off and
//! it flies on, or, once it has stood there for `pad_wait`, it starts
//! again. Crashed, it stays where it is for `pause`, or until it is
//! restarted by its `restart` input; then it starts again where it
//! started, with a full tank. A restart starts it again however it is,
//! landed or flying too. The arithmetic is tcs-sim's
//! `physical::lander`.
//!
//! # Sky
//!
//! The lander's sky, its stars, is sent by its `sky` output, records a
//! simulated device sends [`STARS_IN_A_PACKET`] at a time, round and
//! round, so that a ground station that misses one has it again on the next
//! pass. Each is [`STAR_RECORD`] bytes, most significant byte first: the
//! sky's generation and how many stars it has, two bytes each; the star's
//! number, from nought, two bytes; its radius, in tenths of a pixel of a
//! scene [`SKY_WIDTH`] pixels wide, and its brightness, from nought to
//! 255, a byte each; and its place across and up, in centimetres, four
//! bytes each. A ground station that has every star of a generation drives
//! `sky_quench` to that generation, and the lander stops sending until its
//! sky is made again, with a new generation.
//!
//! # Ratings
//!
//! tcs-sim's window rates each landing (see its `landing_rating`) and gives
//! the rating to the lander: it drives `rating` to it and
//! `rating_autoland` to whether Autoland helped, then `rated` to a new
//! count, which takes the two, stamped with the time, into the lander's
//! latest [`RATINGS_KEPT`] ratings. Its `ratings` output sends them as
//! records, the latest first, round and round as the sky goes, so that the
//! ground lists them. Each is [`STAR_RECORD`] bytes, most significant byte
//! first: when, in milliseconds since the Unix epoch, eight bytes; the
//! rating, in tenths of a percent, two bytes; one for Autoland's help and
//! nought for none, a byte; and five bytes of nought.
//!
//! # Lights
//!
//! The lander's white strobes are the vehicle's: lit while its `lights`
//! input is asserted and dark while it isn't, so that the vehicle flashes
//! them, as the lander example's rectangular wave does. Its green light is
//! steady, and the pad's lights are the pad's, not the vehicle's: tcs-sim
//! flashes those itself.
//!
//! # Appearance
//!
//! How a window draws the lander, `appearance`, changes nothing of its
//! flight: `lander`, the default, draws its outline, with flame for its
//! engines' plumes and fragments of it for a crash's debris; `sleigh`
//! draws a sleigh with Santa Claus in it, fitted to the outline, with
//! sparkles for the plumes and wrapped presents for the debris. The
//! outline is what meets the ground either way, so a sleigh's outline is
//! the sleigh's.

use tcsos::time::Duration;

use serde::{Deserialize, Serialize};

use super::setting::{positive, quantity, time_of};
use super::terminal::{Kind, Terminal};
use crate::unit::Unit;

/// Its terminals.
pub const TERMINALS: &[Terminal] = &[
    Terminal::input("throttle_x", Kind::Value(Unit::Ratio)),
    Terminal::input("throttle_y", Kind::Value(Unit::Ratio)),
    Terminal::output("x", Kind::Value(Unit::Metre)),
    Terminal::output("y", Kind::Value(Unit::Metre)),
    Terminal::output("velocity_x", Kind::Value(Unit::MetrePerSecond)),
    Terminal::output("velocity_y", Kind::Value(Unit::MetrePerSecond)),
    Terminal::output("fuel", Kind::Value(Unit::Ratio)),
    Terminal::output("landed", Kind::Decision),
    Terminal::output("crashed", Kind::Decision),
    Terminal::output(
        "acceleration_x",
        Kind::Value(Unit::MetrePerSecondSquared),
    ),
    Terminal::output(
        "acceleration_y",
        Kind::Value(Unit::MetrePerSecondSquared),
    ),
    // Starts it again at once, at its start with a full tank, each time it
    // is driven to a new value other than nought: what the ground's Restart
    // sends, a count, so that each press differs from the last.
    Terminal::input("restart", Kind::Decision),
    // Its sky's records: see the module's "Sky".
    Terminal::output("sky", Kind::Records),
    // Driven to the generation of its sky that the ground has whole: while
    // it is the sky's own, the sky is not sent.
    Terminal::input("sky_quench", Kind::Decision),
    // A landing's rating, as tcs-sim's window shows it, a share of one:
    // what `rated` takes into its ratings. See the module's "Ratings".
    Terminal::input("rating", Kind::Value(Unit::Ratio)),
    // Whether Autoland flew any of that landing past its first two
    // seconds: the rating's *w/ Autoland*.
    Terminal::input("rating_autoland", Kind::Decision),
    // Takes `rating` and `rating_autoland` into its ratings, stamped with
    // the time, each time it is driven to a new value other than nought: a
    // count, as `restart` is, so that two equal ratings are two.
    Terminal::input("rated", Kind::Decision),
    // Its latest ratings' records: see the module's "Ratings".
    Terminal::output("ratings", Kind::Records).said_as_ratings(),
    // Its white strobes, lit while it is asserted: see the module's
    // "Lights".
    Terminal::input("lights", Kind::Decision),
];

/// How many ratings the lander keeps, and sends: the latest.
pub const RATINGS_KEPT: usize = 20;

/// One rating, as a record of `ratings` carries it: [`STAR_RECORD`] bytes,
/// so that a simulated device sends it as it sends a star.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RatingRecord {
    /// When the landing was rated, in milliseconds since the Unix epoch.
    pub when: u64,
    /// The rating, a share of one.
    pub rating: f64,
    /// Whether Autoland helped fly the landing.
    pub autoland: bool,
}

impl RatingRecord {
    /// Its bytes, as the module's "Ratings" lays them out.
    ///
    /// # Returns
    ///
    /// The record. A rating is held between nought and one.
    pub fn to_bytes(&self) -> [u8; STAR_RECORD] {
        let mut out = [0u8; STAR_RECORD];
        out[0..8].copy_from_slice(&self.when.to_be_bytes());
        let tenths = (self.rating * 1000.0).round().clamp(0.0, 1000.0) as u16;
        out[8..10].copy_from_slice(&tenths.to_be_bytes());
        out[10] = u8::from(self.autoland);
        out
    }

    /// A record read back from its bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - The record's bytes.
    ///
    /// # Returns
    ///
    /// The rating, to the tenth of a percent its field holds.
    pub fn from_bytes(bytes: &[u8; STAR_RECORD]) -> RatingRecord {
        let mut when = [0u8; 8];
        when.copy_from_slice(&bytes[0..8]);
        RatingRecord {
            when: u64::from_be_bytes(when),
            rating: f64::from(u16::from_be_bytes([bytes[8], bytes[9]]))
                / 1000.0,
            autoland: bytes[10] != 0,
        }
    }
}

impl RatingRecord {
    /// The rating as a panel says it: its percentage, to the tenth its
    /// field holds; who flew it, `Autoland` where Autoland helped and `by
    /// hand` where nothing did; and the time of day it was rated, as every
    /// time in a panel is said: `87.5%, Autoland, 10:03:12`.
    ///
    /// # Arguments
    ///
    /// * `out` - Where it is written, after what is there.
    ///
    /// # Errors
    ///
    /// Whatever `out` refuses.
    pub fn write_said(
        &self,
        out: &mut impl std::fmt::Write,
    ) -> std::fmt::Result {
        let who = if self.autoland { "Autoland" } else { "by hand" };
        write!(out, "{:.1}%, {who}, ", self.rating * 100.0)?;
        crate::Timestamp::at(
            tcsos::time::UNIX_EPOCH + Duration::from_millis(self.when),
        )
        .write_time_of_day(out)
    }
}

/// Writes what a panel says a packet of `ratings` held: each rating, as
/// [`RatingRecord::write_said`] says it, the latest first, separated by
/// semicolons.
///
/// # Arguments
///
/// * `data` - The packet: whole records, [`STAR_RECORD`] bytes each.
/// * `out`  - Where it is written, after what is there.
///
/// # Returns
///
/// Whether anything was written: nothing for a packet that is empty or not
/// whole records, whose bytes say what is wrong better than words would.
pub fn write_ratings_said(data: &[u8], out: &mut impl std::fmt::Write) -> bool {
    let (records, rest) = data.as_chunks::<STAR_RECORD>();
    if records.is_empty() || !rest.is_empty() {
        return false;
    }
    for (n, record) in records.iter().enumerate() {
        let separated = if n == 0 { Ok(()) } else { out.write_str("; ") };
        if separated
            .and_then(|()| RatingRecord::from_bytes(record).write_said(out))
            .is_err()
        {
            return false;
        }
    }
    true
}

/// What a panel says a packet of `ratings` held, as [`write_ratings_said`]
/// writes it.
///
/// # Arguments
///
/// * `data` - The packet.
///
/// # Returns
///
/// The words, or `None` where nothing was written.
pub fn ratings_said(data: &[u8]) -> Option<String> {
    let mut said = String::new();
    write_ratings_said(data, &mut said).then_some(said)
}

/// How many bytes one of the sky's records is.
pub const STAR_RECORD: usize = 16;

/// How many of the sky's records a packet carries: none is split between
/// two.
pub const STARS_IN_A_PACKET: usize = 4;

/// How wide, in pixels, the scene is that a star's radius is given for.
pub const SKY_WIDTH: f64 = 600.0;

/// One star of the sky, as a record carries it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StarRecord {
    /// The sky's generation: a new one each time the sky is made.
    pub generation: u16,
    /// How many stars the sky has.
    pub total: u16,
    /// Which star this is, from nought.
    pub id: u16,
    /// Its radius, in pixels of a scene [`SKY_WIDTH`] wide.
    pub radius: f64,
    /// Its brightness, from nought to one.
    pub brightness: f64,
    /// Its place across, in metres.
    pub x: f64,
    /// Its place up, in metres.
    pub y: f64,
}

impl StarRecord {
    /// Its bytes, as the module's "Sky" lays them out.
    ///
    /// # Returns
    ///
    /// The record. A radius, brightness or place beyond what its field
    /// holds is held at the most it holds, none below nought.
    pub fn to_bytes(&self) -> [u8; STAR_RECORD] {
        let mut out = [0u8; STAR_RECORD];
        out[0..2].copy_from_slice(&self.generation.to_be_bytes());
        out[2..4].copy_from_slice(&self.total.to_be_bytes());
        out[4..6].copy_from_slice(&self.id.to_be_bytes());
        out[6] = (self.radius * 10.0).round().clamp(0.0, 255.0) as u8;
        out[7] = (self.brightness * 255.0).round().clamp(0.0, 255.0) as u8;
        let centimetres = |m: f64| {
            ((m * 100.0).round().clamp(0.0, f64::from(u32::MAX))) as u32
        };
        out[8..12].copy_from_slice(&centimetres(self.x).to_be_bytes());
        out[12..16].copy_from_slice(&centimetres(self.y).to_be_bytes());
        out
    }

    /// A record read back from its bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - The record's bytes.
    ///
    /// # Returns
    ///
    /// The star, to the precision its fields hold.
    pub fn from_bytes(bytes: &[u8; STAR_RECORD]) -> StarRecord {
        let two = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        let four = |at: usize| {
            f64::from(u32::from_be_bytes([
                bytes[at],
                bytes[at + 1],
                bytes[at + 2],
                bytes[at + 3],
            ]))
        };
        StarRecord {
            generation: two(0),
            total: two(2),
            id: two(4),
            radius: f64::from(bytes[6]) / 10.0,
            brightness: f64::from(bytes[7]) / 255.0,
            x: four(8) / 100.0,
            y: four(12) / 100.0,
        }
    }
}

/// Everything it states, by the name a file writes, the
/// `component` naming it apart: the one list, from which an editor builds
/// its form.
pub const SETTINGS: &[&str] = &[
    "dry_mass",
    "fuel",
    "isp",
    "thrust_x",
    "thrust_y",
    "gravity",
    "x",
    "y",
    "width",
    "height",
    "ground",
    "pad",
    "outline",
    "landing_speed",
    "landing_drift",
    "pause",
    "pad_wait",
    "appearance",
    "chimney",
];

/// The steepest a line of the ground may be, in degrees either way.
pub const STEEPEST: f64 = 70.0;

/// The highest the ground may be, as a fraction of the display's height.
pub const HIGHEST_GROUND: f64 = 0.6;

/// The highest the pad may be, as a fraction of the display's height.
pub const HIGHEST_PAD: f64 = 0.2;

/// How far across each of a chimney's walls runs, in metres: so little
/// that it stands straight up, and enough that each of the ground's points
/// is further right than the one before it.
pub const CHIMNEY_WALL: f64 = 0.001;

/// How near two figures that should be equal have to be, as a fraction of
/// the larger: what a figure written in a file to a few places is good to.
const EQUAL_WITHIN: f64 = 1e-6;

/// A lander, as a physical model states it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Lander {
    /// What it is called, which is how a connection or a simulated device
    /// names it.
    #[serde(rename = "component")]
    pub name: String,
    /// Its mass with an empty tank: `"6000 kg"`.
    pub dry_mass: String,
    /// The fuel it starts with: `"2000 kg"`.
    pub fuel: String,
    /// Its thrusters' specific impulse, as a length of time: `"311 s"`.
    pub isp: String,
    /// Its full thrust along X, either way: `"12000 N"`.
    pub thrust_x: String,
    /// Its full thrust along Y, either way: `"24000 N"`.
    pub thrust_y: String,
    /// The gravity it falls in, towards negative Y: `"1.62 m/s2"`, the
    /// Moon's.
    pub gravity: String,
    /// Where it starts, the place between its feet: `"60 m"`.
    pub x: String,
    /// How high it starts: `"540 m"`.
    pub y: String,
    /// The display's width: `"1000 m"`.
    pub width: String,
    /// The display's height: `"600 m"`.
    pub height: String,
    /// The ground, a line of points from the left edge to the right, each
    /// `x,y`, the last followed by its unit: `"0,200 70,260 ... 1000,150
    /// m"`.
    pub ground: String,
    /// The pad, two points of the ground one after the other and level:
    /// `"470,90 530,90 m"`.
    pub pad: String,
    /// The lander's outline: lines of points about the place between its
    /// feet, each `x,y`, the lines parted by `|`, the last point followed by
    /// its unit: `"-15,0 -11,0 | ... m"`.
    pub outline: String,
    /// The fastest it may be going down as it touches the pad and still be
    /// landed: `"3.05 m/s"`, the Apollo lunar module's.
    pub landing_speed: String,
    /// The fastest it may be going sideways as it touches the pad and still
    /// be landed: `"1.22 m/s"`, the Apollo lunar module's.
    pub landing_drift: String,
    /// How long it stays down after a crash before it starts again by
    /// itself: `"3 s"`.
    pub pause: String,
    /// How long it stands on the pad after a landing before it starts
    /// again by itself, unless it lifts off first: `"10 s"`, the
    /// default.
    #[serde(default = "default_pad_wait")]
    pub pad_wait: String,
    /// How a window draws it: `"lander"`, the default, or `"sleigh"`. See
    /// [`Appearance`].
    #[serde(default = "default_appearance")]
    pub appearance: String,
    /// The height of a chimney standing on the pad, whose top is the pad
    /// instead: `"60 m"`. None where it is not stated.
    #[serde(default)]
    pub chimney: Option<String>,
}

/// How a window draws a lander. Its flight is the same whichever it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    /// A lunar lander, drawn from its outline: flame for its plumes, and
    /// fragments of it for a crash's debris.
    #[default]
    Lander,
    /// A sleigh with Santa Claus in it, fitted to its outline: sparkles for
    /// its plumes, and wrapped presents for a crash's debris.
    Sleigh,
}

impl Appearance {
    /// Every appearance, with the name a file writes for it: the one list,
    /// which reading and the complaint are both made from.
    pub const ALL: [(&'static str, Appearance); 2] = [
        ("lander", Appearance::Lander),
        ("sleigh", Appearance::Sleigh),
    ];

    /// Reads an appearance as a file states it: exactly one of the names
    /// in [`Appearance::ALL`], with nothing around it.
    ///
    /// # Arguments
    ///
    /// * `said` - The setting as the file states it.
    ///
    /// # Returns
    ///
    /// The appearance.
    ///
    /// # Errors
    ///
    /// That it is none of them, naming those it may be.
    pub fn of(said: &str) -> Result<Appearance, String> {
        Appearance::ALL
            .iter()
            .find(|(name, _)| *name == said)
            .map(|&(_, appearance)| appearance)
            .ok_or_else(|| {
                let names: Vec<&str> =
                    Appearance::ALL.iter().map(|(name, _)| *name).collect();
                format!(
                    "appearance: \"{said}\" is not an appearance: write one of \
                     {}",
                    names.join(", ")
                )
            })
    }
}

/// The appearance a lander that states none has.
///
/// # Returns
///
/// `"lander"`.
fn default_appearance() -> String {
    "lander".to_string()
}

/// The pad wait a lander that states none has.
///
/// # Returns
///
/// `"10 s"`.
fn default_pad_wait() -> String {
    "10 s".to_string()
}

/// A point, in metres: X to the right and Y up.
pub type Point = (f64, f64);

/// A lander with its figures read and its landscape checked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Resolved {
    /// Kilograms.
    pub dry_mass: f64,
    /// Kilograms.
    pub fuel: f64,
    pub isp: Duration,
    /// Newtons.
    pub thrust_x: f64,
    /// Newtons.
    pub thrust_y: f64,
    /// Metres a second a second, towards negative Y.
    pub gravity: f64,
    /// Where it starts, in metres.
    pub start: Point,
    /// Metres.
    pub width: f64,
    /// Metres.
    pub height: f64,
    /// The ground's points, left to right.
    pub ground: Vec<Point>,
    /// The place in `ground` of the pad's left end; its right end is the
    /// next point.
    pub pad: usize,
    /// The outline's lines, each its points about the place between its
    /// feet.
    pub outline: Vec<Vec<Point>>,
    /// Metres a second.
    pub landing_speed: f64,
    /// Metres a second.
    pub landing_drift: f64,
    /// How long it stays down after a crash.
    pub pause: Duration,
    /// How long it stands on the pad after a landing.
    pub pad_wait: Duration,
    /// How a window draws it.
    pub appearance: Appearance,
    /// The chimney the pad is the top of; none where the pad is on the
    /// ground.
    pub chimney: Option<Chimney>,
}

/// A chimney standing on the pad as stated, whose top is the pad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chimney {
    /// Its height, in metres.
    pub height: f64,
    /// Its foot: the pad's two ends as stated, on the ground.
    pub foot: (Point, Point),
}

impl Resolved {
    /// The lander's extent about the place between its feet: the least and
    /// the most of its outline's X and of its Y.
    ///
    /// # Returns
    ///
    /// `(least x, most x, least y, most y)`, in metres.
    pub fn extent(&self) -> (f64, f64, f64, f64) {
        let points = self.outline.iter().flatten();
        points.fold(
            (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
            |(x0, x1, y0, y1), &(x, y)| {
                (x0.min(x), x1.max(x), y0.min(y), y1.max(y))
            },
        )
    }

    /// The pad's two ends.
    ///
    /// # Returns
    ///
    /// Its left end and its right end.
    pub fn pad_ends(&self) -> (Point, Point) {
        (self.ground[self.pad], self.ground[self.pad + 1])
    }

    /// The pad's two ends as the file states them: the chimney's foot,
    /// where a chimney stands on it, and the pad's ends otherwise.
    ///
    /// # Returns
    ///
    /// Its left end and its right end.
    pub fn stated_pad_ends(&self) -> (Point, Point) {
        self.chimney.map_or_else(|| self.pad_ends(), |c| c.foot)
    }
}

/// Reads lines of points, `x,y x,y ... m`, in metres, as written: a
/// single space between points, `" | "` between lines, and a single space
/// before the unit.
///
/// # Arguments
///
/// * `what` - The setting's name, for the complaint.
/// * `said` - The setting as the file states it.
///
/// # Returns
///
/// The lines of points, parted where the setting writes `|`.
///
/// # Errors
///
/// What is wrong: a space, a tab or a line break around it, more than one
/// space between points, no unit, a unit other than metres, a point that
/// is not two numbers parted by a comma, or a line with fewer than two
/// points.
pub fn lines_of(what: &str, said: &str) -> Result<Vec<Vec<Point>>, String> {
    super::setting::spaced_as_written(what, said)?;
    let Some(points) = said.strip_suffix(" m") else {
        return Err(format!(
            "{what}: \"{said}\" ends without its unit: write the points, \
             each x,y, and then m, for metres"
        ));
    };
    let mut lines = Vec::new();
    for line in points.split(" | ") {
        let mut read = Vec::new();
        for point in line.split(' ') {
            if point.is_empty() {
                return Err(format!(
                    "{what}: \"{}\" has more than one space between two \
                     points, or a space at a line's end: write a single \
                     space between points, and \" | \" between lines",
                    said.escape_debug()
                ));
            }
            let numbers: Vec<&str> = point.split(',').collect();
            let parsed = match numbers.as_slice() {
                [x, y] => x.parse::<f64>().ok().zip(y.parse::<f64>().ok()),
                _ => None,
            };
            match parsed {
                Some((x, y)) if x.is_finite() && y.is_finite() => {
                    read.push((x, y))
                }
                _ => {
                    return Err(format!(
                        "{what}: \"{point}\" is not a point: write it x,y, \
                         two numbers and a comma between them"
                    ))
                }
            }
        }
        if read.len() < 2 {
            return Err(format!(
                "{what}: a line has fewer than two points, and a line needs \
                 a point at each end"
            ));
        }
        lines.push(read);
    }
    Ok(lines)
}

/// Says whether two figures are equal, to what a figure written in a file
/// is good to.
///
/// # Arguments
///
/// * `a` - One.
/// * `b` - The other.
///
/// # Returns
///
/// Whether they are.
fn equal(a: f64, b: f64) -> bool {
    (a - b).abs() <= EQUAL_WITHIN * a.abs().max(b.abs()).max(1.0)
}

impl Lander {
    /// Reads its figures, and holds its landscape to the rules the module
    /// says it keeps.
    ///
    /// # Returns
    ///
    /// Them.
    ///
    /// # Errors
    ///
    /// What is wrong with the first that does not read, or with the
    /// landscape, naming it.
    pub fn resolve(&self) -> Result<Resolved, String> {
        let width = positive("width", &self.width, Some("m"))?;
        let height = positive("height", &self.height, Some("m"))?;
        let ground = match lines_of("ground", &self.ground)?.as_slice() {
            [line] => line.clone(),
            _ => return Err("ground: is one line, with no | in it".to_string()),
        };
        let outline = lines_of("outline", &self.outline)?;
        let resolved = Resolved {
            dry_mass: positive("dry_mass", &self.dry_mass, Some("kg"))?,
            fuel: positive("fuel", &self.fuel, Some("kg"))?,
            isp: time_of("isp", &self.isp)?,
            thrust_x: positive("thrust_x", &self.thrust_x, Some("N"))?,
            thrust_y: positive("thrust_y", &self.thrust_y, Some("N"))?,
            gravity: positive("gravity", &self.gravity, Some("m/s2"))?,
            start: (
                quantity("x", &self.x, Some("m"))?,
                quantity("y", &self.y, Some("m"))?,
            ),
            width,
            height,
            pad: pad_of(&ground, &self.pad)?,
            ground,
            outline,
            landing_speed: positive(
                "landing_speed",
                &self.landing_speed,
                Some("m/s"),
            )?,
            landing_drift: positive(
                "landing_drift",
                &self.landing_drift,
                Some("m/s"),
            )?,
            pause: time_of("pause", &self.pause)?,
            pad_wait: time_of("pad_wait", &self.pad_wait)?,
            appearance: Appearance::of(&self.appearance)?,
            chimney: None,
        };
        landscape_kept(&resolved)?;
        match &self.chimney {
            None => Ok(resolved),
            Some(said) => {
                let height = positive("chimney", said, Some("m"))?;
                with_chimney(resolved, height)
            }
        }
    }
}

/// A lander's landscape with a chimney built on its pad: the pad's two
/// points become the chimney's foot, a wall a [`CHIMNEY_WALL`]'s run
/// across rising from each to its top, which is the pad.
///
/// # Arguments
///
/// * `l`      - The lander, its landscape kept as stated.
/// * `height` - The chimney's height, in metres.
///
/// # Returns
///
/// The lander, its ground and its pad the chimney's.
///
/// # Errors
///
/// That its top is higher than the ground may be.
pub fn with_chimney(mut l: Resolved, height: f64) -> Result<Resolved, String> {
    let foot = l.pad_ends();
    let ((x0, y), (x1, _)) = foot;
    let top = y + height;
    let highest = HIGHEST_GROUND * l.height;
    if top > highest * (1.0 + EQUAL_WITHIN) {
        return Err(format!(
            "chimney: its top, {top} m, the pad's {y} m and its {height} m, \
             is higher than {highest} m, 60% of the height: make it lower"
        ));
    }
    let tops = [(x0 + CHIMNEY_WALL, top), (x1 - CHIMNEY_WALL, top)];
    l.ground.splice(l.pad + 1..l.pad + 1, tops);
    l.pad += 1;
    l.chimney = Some(Chimney { height, foot });
    Ok(l)
}

/// Finds the pad among the ground's points.
///
/// # Arguments
///
/// * `ground` - The ground's points.
/// * `pad`    - The pad as the file states it.
///
/// # Returns
///
/// The place in `ground` of its left end.
///
/// # Errors
///
/// That it is not two points, or not two points of the ground one after the
/// other.
fn pad_of(ground: &[Point], pad: &str) -> Result<usize, String> {
    let ends = match lines_of("pad", pad)?.as_slice() {
        [line] if line.len() == 2 => (line[0], line[1]),
        _ => return Err("pad: is two points, its ends".to_string()),
    };
    let same = |a: Point, b: Point| equal(a.0, b.0) && equal(a.1, b.1);
    ground
        .windows(2)
        .position(|pair| same(pair[0], ends.0) && same(pair[1], ends.1))
        .ok_or_else(|| {
            "pad: its ends are not two points of the ground, one after the \
             other"
                .to_string()
        })
}

/// Holds a lander's landscape, and where it starts, to the rules the module
/// says it keeps.
///
/// # Arguments
///
/// * `l` - The lander.
///
/// # Errors
///
/// The first rule broken, saying where.
fn landscape_kept(l: &Resolved) -> Result<(), String> {
    let first = l.ground[0];
    let last = l.ground[l.ground.len() - 1];
    if !equal(first.0, 0.0) || !equal(last.0, l.width) {
        return Err(format!(
            "ground: runs from x = {} m to x = {} m, and it runs from the \
             left edge, nought, to the right, {} m",
            first.0, last.0, l.width
        ));
    }
    let steepest = STEEPEST.to_radians().tan();
    for pair in l.ground.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        if x1 <= x0 {
            return Err(format!(
                "ground: {x1},{y1} is not to the right of {x0},{y0}, and \
                 each point is further right than the one before it"
            ));
        }
        if (y1 - y0).abs() > steepest * (x1 - x0) * (1.0 + EQUAL_WITHIN) {
            return Err(format!(
                "ground: from {x0},{y0} to {x1},{y1} is steeper than \
                 {STEEPEST} degrees"
            ));
        }
    }
    let top = HIGHEST_GROUND * l.height;
    if let Some(&(x, y)) = l
        .ground
        .iter()
        .find(|&&(_, y)| y < 0.0 || y > top * (1.0 + EQUAL_WITHIN))
    {
        return Err(format!(
            "ground: {x},{y} is below nought or higher than {top} m, 60% of \
             the height"
        ));
    }
    let ((x0, y0), (x1, y1)) = l.pad_ends();
    if !equal(y0, y1) {
        return Err(format!("pad: from {x0},{y0} to {x1},{y1} is not level"));
    }
    let (least_x, most_x, _, _) = l.extent();
    let lander = most_x - least_x;
    if x1 - x0 < lander * (1.0 - EQUAL_WITHIN) {
        return Err(format!(
            "pad: is {} m wide, narrower than the lander, {} m: make it at \
             least as wide as the lander's outline",
            x1 - x0,
            lander
        ));
    }
    let middle = (x0 + x1) / 2.0;
    if middle < l.width / 4.0 || middle > 3.0 * l.width / 4.0 {
        return Err(format!(
            "pad: its middle, {middle} m, is not within the middle half of \
             the width, {} m to {} m",
            l.width / 4.0,
            3.0 * l.width / 4.0
        ));
    }
    if y0 > HIGHEST_PAD * l.height * (1.0 + EQUAL_WITHIN) {
        return Err(format!(
            "pad: at {y0} m, is higher than {} m, a fifth of the height",
            HIGHEST_PAD * l.height
        ));
    }
    let (least_x, most_x, least_y, most_y) = l.extent();
    let (x, y) = l.start;
    if x + least_x < 0.0
        || x + most_x > l.width
        || y + least_y < 0.0
        || y + most_y > l.height
    {
        return Err(format!(
            "x, y: the lander, starting at {x},{y}, is not wholly within the \
             display"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A packet of ratings is said a rating at a time, the percentage to
    /// the tenth, who flew it and when; one that is not whole records is
    /// not said at all.
    #[test]
    fn ratings_are_said_as_they_read() {
        let first = RatingRecord {
            when: 3_661_000,
            rating: 0.875,
            autoland: true,
        };
        let second = RatingRecord {
            when: 7_322_000,
            rating: 0.5004,
            autoland: false,
        };
        let mut packet = first.to_bytes().to_vec();
        packet.extend_from_slice(&second.to_bytes());
        assert_eq!(
            ratings_said(&packet).as_deref(),
            Some("87.5%, Autoland, 01:01:01; 50.0%, by hand, 02:02:02")
        );
        assert_eq!(ratings_said(&packet[..20]), None);
        assert_eq!(ratings_said(&[]), None);
        let ratings = TERMINALS.iter().find(|t| t.name == "ratings");
        assert_eq!(
            ratings.and_then(|t| t.said(&first.to_bytes())).as_deref(),
            Some("87.5%, Autoland, 01:01:01")
        );
    }

    /// A star's record reads back as it was written, to its fields'
    /// precision, laid out as the module's "Sky" says.
    #[test]
    fn a_star_record_reads_back() {
        let star = StarRecord {
            generation: 3,
            total: 300,
            id: 299,
            radius: 1.5,
            brightness: 0.6,
            x: 682.65,
            y: 389.97,
        };
        let bytes = star.to_bytes();
        assert_eq!(&bytes[..8], &[0, 3, 1, 44, 1, 43, 15, 153]);
        assert_eq!(&bytes[8..12], &68265u32.to_be_bytes());
        let back = StarRecord::from_bytes(&bytes);
        assert_eq!((back.generation, back.total, back.id), (3, 300, 299));
        assert_eq!((back.radius, back.x, back.y), (1.5, 682.65, 389.97));
        assert!((back.brightness - 0.6).abs() < 0.5 / 255.0);
        // Beyond its fields, held at their ends.
        let wild = StarRecord {
            radius: 40.0,
            brightness: 2.0,
            x: -1.0,
            ..star
        };
        let bytes = wild.to_bytes();
        assert_eq!((bytes[6], bytes[7]), (255, 255));
        assert_eq!(&bytes[8..12], &[0, 0, 0, 0]);
    }

    /// A lander as the lander example states it.
    ///
    /// # Returns
    ///
    /// It.
    pub(crate) fn example() -> Lander {
        Lander {
            name: "lander".to_string(),
            dry_mass: "6000 kg".to_string(),
            fuel: "2000 kg".to_string(),
            isp: "311 s".to_string(),
            thrust_x: "12000 N".to_string(),
            thrust_y: "24000 N".to_string(),
            gravity: "1.62 m/s2".to_string(),
            x: "60 m".to_string(),
            y: "540 m".to_string(),
            width: "1000 m".to_string(),
            height: "600 m".to_string(),
            ground: "0,200 200,300 470,90 530,90 800,250 1000,150 m"
                .to_string(),
            pad: "470,90 530,90 m".to_string(),
            outline: "-15,0 15,0 15,30 -15,30 -15,0 m".to_string(),
            landing_speed: "3.05 m/s".to_string(),
            landing_drift: "1.22 m/s".to_string(),
            pause: "3 s".to_string(),
            pad_wait: "10 s".to_string(),
            appearance: "lander".to_string(),
            chimney: None,
        }
    }

    /// A lander and its landscape read as stated.
    #[test]
    fn a_lander_reads() {
        let l = example().resolve().expect("it reads");
        assert_eq!(l.ground.len(), 6);
        assert_eq!(l.pad, 2);
        assert_eq!(l.pad_ends(), ((470.0, 90.0), (530.0, 90.0)));
        assert_eq!(l.extent(), (-15.0, 15.0, 0.0, 30.0));
        assert_eq!(l.start, (60.0, 540.0));
    }

    /// Each rule of the landscape is held to.
    #[test]
    fn the_landscape_keeps_its_rules() {
        let refused = |change: &dyn Fn(&mut Lander), says: &str| {
            let mut l = example();
            change(&mut l);
            let why = l.resolve().expect_err("refused");
            assert!(why.contains(says), "{why}");
        };
        refused(
            &|l| l.ground = "0,200 470,90 530,90 990,150 m".to_string(),
            "to the right, 1000 m",
        );
        refused(
            &|l| {
                l.ground = "0,200 100,500 470,90 530,90 1000,150 m".to_string()
            },
            "steeper than",
        );
        refused(
            &|l| {
                l.ground = "0,200 200,370 470,90 530,90 1000,150 m".to_string()
            },
            "higher than 360 m",
        );
        refused(&|l| l.pad = "200,300 470,90 m".to_string(), "not level");
        refused(
            &|l| {
                l.ground = "0,200 200,300 485,90 514,90 800,250 1000,150 m"
                    .to_string();
                l.pad = "485,90 514,90 m".to_string();
            },
            "narrower than the lander",
        );
        refused(
            &|l| {
                l.ground = "0,90 60,90 300,200 1000,150 m".to_string();
                l.pad = "0,90 60,90 m".to_string();
            },
            "middle half",
        );
        refused(
            &|l| {
                l.ground = "0,200 470,150 530,150 1000,150 m".to_string();
                l.pad = "470,150 530,150 m".to_string();
            },
            "a fifth of the height",
        );
        refused(&|l| l.pad = "530,90 800,250 m".to_string(), "not level");
        refused(&|l| l.pad = "100,90 160,90 m".to_string(), "not two points");
        refused(&|l| l.y = "590 m".to_string(), "wholly within");
        refused(&|l| l.ground = "0,200 1000,150".to_string(), "its unit");
        refused(&|l| l.outline = "-15,0 15 m".to_string(), "not a point");
    }

    /// A pad as wide as the lander, or wider than twice its width, is
    /// taken: the rule is that it is no narrower than the lander.
    #[test]
    fn a_pad_at_least_as_wide_as_the_lander_reads() {
        for (ground, pad) in [
            (
                "0,200 200,300 485,90 515,90 800,250 1000,150 m",
                "485,90 515,90 m",
            ),
            (
                "0,200 200,300 400,90 600,90 800,250 1000,150 m",
                "400,90 600,90 m",
            ),
        ] {
            let mut l = example();
            l.ground = ground.to_string();
            l.pad = pad.to_string();
            l.resolve().expect("it reads");
        }
    }

    /// A chimney stands on the pad, its walls straight up from the pad's
    /// ends, its top the pad: the stated pad held to its rules, the
    /// chimney's top to the ground's height. None stated, none stands.
    #[test]
    fn a_chimney_stands_on_the_pad() {
        let mut l = example();
        assert_eq!(l.resolve().unwrap().chimney, None);
        l.chimney = Some("60 m".to_string());
        let r = l.resolve().expect("it reads");
        assert_eq!(
            r.chimney,
            Some(Chimney {
                height: 60.0,
                foot: ((470.0, 90.0), (530.0, 90.0))
            })
        );
        assert_eq!(r.stated_pad_ends(), ((470.0, 90.0), (530.0, 90.0)));
        assert_eq!(
            r.ground,
            vec![
                (0.0, 200.0),
                (200.0, 300.0),
                (470.0, 90.0),
                (470.0 + CHIMNEY_WALL, 150.0),
                (530.0 - CHIMNEY_WALL, 150.0),
                (530.0, 90.0),
                (800.0, 250.0),
                (1000.0, 150.0),
            ]
        );
        assert_eq!(
            r.pad_ends(),
            ((470.0 + CHIMNEY_WALL, 150.0), (530.0 - CHIMNEY_WALL, 150.0))
        );
        // Its top as high as the ground may be, and no higher.
        l.chimney = Some("270 m".to_string());
        assert!(l.resolve().is_ok());
        l.chimney = Some("271 m".to_string());
        let why = l.resolve().expect_err("refused");
        assert!(why.contains("chimney: its top, 361 m"), "{why}");
        for wrong in ["0 m", "-5 m", "60", "60 ft", "sixty m"] {
            l.chimney = Some(wrong.to_string());
            let why = l.resolve().expect_err(wrong);
            assert!(why.contains("chimney"), "{wrong}: {why}");
        }
        // The pad stated is held to the pad's rules, the chimney's top
        // not: a pad that stands too high is refused, chimney or none.
        l.chimney = Some("60 m".to_string());
        l.ground = "0,200 200,300 470,130 530,130 800,250 1000,150 m".into();
        l.pad = "470,130 530,130 m".to_string();
        let why = l.resolve().expect_err("refused");
        assert!(why.contains("a fifth of the height"), "{why}");
    }

    /// Points are read as written: a single space between them and
    /// before the unit, and " | " between lines; any other spacing is
    /// refused, saying how to write it.
    #[test]
    fn points_are_read_as_written() {
        assert_eq!(
            lines_of("outline", "0,0 1,0 | 2,0 3,1 m"),
            Ok(vec![
                vec![(0.0, 0.0), (1.0, 0.0)],
                vec![(2.0, 0.0), (3.0, 1.0)]
            ])
        );
        for (said, says) in [
            ("0,0 1,0 m ", "around it"),
            (" 0,0 1,0 m", "around it"),
            ("0,0  1,0 m", "more than one space"),
            ("0,0 1,0  m", "more than one space"),
            ("0,0 1,0  | 2,0 3,1 m", "more than one space"),
            ("0,0\t1,0 m", "is not a point"),
            ("0,0 1,0|2,0 3,1 m", "is not a point"),
            ("0,0 1,0m", "ends without its unit"),
        ] {
            let why = lines_of("outline", said).expect_err(said);
            assert!(why.starts_with("outline: "), "{said:?}: {why}");
            assert!(why.contains(says), "{said:?}: {why}");
        }
    }

    /// The appearance reads as one of its names exactly, and is the
    /// lander's where it is not stated.
    #[test]
    fn the_appearance_reads_exactly() {
        let mut l = example();
        assert_eq!(l.resolve().unwrap().appearance, Appearance::Lander);
        l.appearance = "sleigh".to_string();
        assert_eq!(l.resolve().unwrap().appearance, Appearance::Sleigh);
        for wrong in ["Sleigh", " sleigh", "sleigh ", "", "sled"] {
            l.appearance = wrong.to_string();
            let why = l.resolve().expect_err("refused");
            assert!(why.contains("write one of lander, sleigh"), "{why}");
        }
        let unstated: Lander = serde_norway::from_str(
            "component: lander\ndry_mass: 1 kg\nfuel: 1 kg\nisp: 1 s\n\
             thrust_x: 1 N\nthrust_y: 1 N\ngravity: 1 m/s2\nx: 1 m\n\
             y: 1 m\nwidth: 1 m\nheight: 1 m\nground: 0,0 1,0 m\n\
             pad: 0,0 1,0 m\noutline: 0,0 1,0 m\nlanding_speed: 1 m/s\n\
             landing_drift: 1 m/s\npause: 1 s\n",
        )
        .expect("it parses");
        assert_eq!(unstated.appearance, "lander");
    }
}
