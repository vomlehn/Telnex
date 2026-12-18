//! The physical world the simulated devices measure and act on.
//!
//! Where `node` holds the simulations of the hardware at the far end of each
//! node, this holds what that hardware would sense and change: the components
//! of the vehicle's physical model -- see `tcsprotocol::node::physical` --
//! each a part simulated alone, joined into one [`World`](crate::node::physical::world::World) that is
//! advanced from event to event as the simulated devices ask about it. So what
//! a sensor reports follows from what the vehicle did.
//!
//! A simulated device is joined to one terminal of the world, which is what
//! its entry's `connects` names: it reports an output, or drives an input. That
//! is its [`Attachment`](crate::node::physical::Attachment).

pub mod battery;
pub mod body;
pub mod bus;
pub mod clock;
pub mod component;
pub mod constant;
pub mod depends;
pub mod display;
pub mod engine;
pub mod heater;
pub mod joystick_3_4;
pub mod lander;
pub mod load;
pub mod network;
pub mod queue;
pub mod random;
pub mod selector_switch;
pub mod sensor;
pub mod sky;
pub mod slider;
pub mod solar_array;
pub mod sun;
pub mod supply;
pub mod thermal_mass;
pub mod toggle_switch;
pub mod world;

use tcsos::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tcsos::sync::{Arc, Mutex, MutexGuard};
use tcsos::time::Instant;

use tcsprotocol::link_type::Basic;
use tcsprotocol::node::physical::{typed, Place};
use tcsprotocol::node::vehicle::compute::{from_value, Format, ToValueParams};
use tcsprotocol::unit::Unit;

use crate::running::Running;

use sensor::Sensor;
use world::World;

/// What one simulated device is to the world.
///
/// Held by the device rather than by the world, because it is the
/// device's business: a sensor's thread asks the world what its terminal
/// is when a packet is due, and a heater's thread tells it when the vehicle
/// drives it.
#[derive(Debug, Clone)]
pub enum Attachment {
    /// It reports this output, from a place this far from what the output
    /// says, in this encoding.
    Reports {
        world: Arc<World>,
        place: Place,
        /// In the output's unit.
        offset: f64,
        /// Taken from the conversion the readings go to, so the vehicle
        /// reads back what the output is: see
        /// `tcsprotocol::graph::simulated::reading_of`.
        reading: ToValueParams,
        /// What the sensor gets wrong, and what it has got wrong so far.
        sensor: Arc<Sensor>,
    },
    /// It signals this output, a decision, as the text `1` or `0`, or a
    /// control's value in its type's encoding: at once when it changes, and
    /// again every packet interval.
    Signals {
        world: Arc<World>,
        place: Place,
        /// What it last said, as the bits of the value: what a change is a
        /// change from. Shared by the copies of its device's configuration.
        said: Arc<AtomicU64>,
        /// The type of a control's value, sent in its encoding; `None` for
        /// a decision.
        basic: Option<Basic>,
    },
    /// It drives this input to what the vehicle sends it: a decision where
    /// `unit` is `None`, and a value in that unit where it is not -- while
    /// its panel has it enabled: see [`Power`].
    Drives {
        world: Arc<World>,
        place: Place,
        unit: Option<Unit>,
        /// The type of a display's value, taken in its encoding, where it
        /// drives a display: `unit` is then `None`.
        basic: Option<Basic>,
        /// Whether it is enabled, and what the vehicle last sent it.
        /// Shared by the copies of its device's configuration and by a
        /// thermostat tcs-sim simulates, so that all of them see the one
        /// panel.
        power: Arc<Power>,
    },
    /// It sends this output's records, a few whole ones to a packet, round
    /// and round, and nothing while they are quenched: a lander's sky.
    Streams {
        world: Arc<World>,
        place: Place,
        /// The record its next packet starts with. Shared by the copies of
        /// its device's configuration.
        next: Arc<tcsos::sync::atomic::AtomicUsize>,
    },
    /// It pulls each of a GPIO device's lines, in the order its node names
    /// them, to one of these decision outputs: high while the output is on.
    Pulls {
        world: Arc<World>,
        places: Vec<Place>,
    },
    /// It is a chip measuring each of these outputs, by the name its part
    /// gives the measurement: see `crate::node::chip`.
    Measures {
        world: Arc<World>,
        places: Vec<(String, Place)>,
    },
    /// It is an event device whose axes, in the order its node names them,
    /// are each one of these ratio outputs, from minus one to one, scaled
    /// to the axis's range: see [`Attachment::positions`].
    Axes {
        world: Arc<World>,
        /// Each axis's output, and the least and greatest value its node
        /// states for it.
        axes: Vec<(Place, i32, i32)>,
    },
}

/// Whether a driven part is enabled in its device's panel, and what the
/// vehicle last sent it.
///
/// The panel's button is the one control a device has, and for a part the
/// vehicle drives -- a heater -- it is the part's power: one that is not
/// enabled is unpowered, or has failed, and stays off whatever the vehicle
/// decides, its input held at nought. Nothing aboard changes, and the
/// ground sees it only by what the world does without it: a zone that
/// cools.
///
/// What arrives while it is disabled is still kept, the latest replacing
/// the one before, and enabling it applies that at once: the vehicle sends
/// a decision whenever it decides, but a heater that waited for the next
/// change before going on would sit cold through a whole band. A part that
/// was never sent anything stays at nought.
#[derive(Debug)]
pub struct Power {
    /// Whether it is enabled: the same flag as its device's
    /// `DeviceConfig::sending`, which the panel's button sets.
    enabled: Arc<AtomicBool>,
    /// Whether what it drives is a heater, which its panel says is heating
    /// rather than on.
    heater: bool,
    /// What it has been sent and what it holds the world's input at.
    held: Mutex<Powered>,
}

/// What a driven part has been sent, and what it holds its input at.
#[derive(Debug, Default, Clone, Copy)]
struct Powered {
    /// What the vehicle last sent, as the value to drive to; `None` until
    /// anything has come.
    latest: Option<f64>,
    /// What the world's input is held at by this part: nought while it is
    /// disabled, and the latest while it is enabled.
    applied: f64,
}

/// What a driven part is doing, as its panel says it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Driving {
    /// Disabled in its panel, so held at nought.
    Disabled,
    /// Enabled, and held at this.
    At(f64),
}

impl Power {
    /// Makes the power of a driven part.
    ///
    /// # Arguments
    ///
    /// * `enabled` - Whether it starts enabled: false for a device whose
    ///               panel has not been pressed.
    /// * `heater`  - Whether what it drives is a heater.
    ///
    /// # Returns
    ///
    /// Its power, with nothing yet sent to it.
    pub fn new(enabled: bool, heater: bool) -> Power {
        Power {
            enabled: Arc::new(AtomicBool::new(enabled)),
            heater,
            held: Mutex::new(Powered::default()),
        }
    }

    /// The flag that says whether it is enabled, for its device's
    /// configuration to share as its `sending`.
    pub fn enabled_flag(&self) -> Arc<AtomicBool> {
        self.enabled.clone()
    }

    /// Locks what it holds, even after a panic elsewhere: what it holds is
    /// two numbers, never half written.
    fn held(&self) -> MutexGuard<'_, Powered> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Attachment {
    /// The world it is joined to, which every attachment of one simulator
    /// shares.
    ///
    /// # Returns
    ///
    /// The world.
    pub fn world(&self) -> &Arc<world::World> {
        match self {
            Attachment::Reports { world, .. }
            | Attachment::Signals { world, .. }
            | Attachment::Drives { world, .. }
            | Attachment::Streams { world, .. }
            | Attachment::Pulls { world, .. }
            | Attachment::Measures { world, .. }
            | Attachment::Axes { world, .. } => world,
        }
    }

    /// What a panel shows of a packet this device sent or was sent, as
    /// what it is rather than its bytes: a reading as the number it is,
    /// with its unit; a signal as its state, `landed` or `not landed`, and
    /// records with words of their own, a lander's ratings, in those
    /// words, as `tcsprotocol`'s `Terminal::said` says them; what the
    /// vehicle sent a driven part as the value or the whole number it
    /// drives it to. Its time is shown as it always was, by the panel.
    ///
    /// `None` -- and the panel shows the bytes -- for a sky's records and a
    /// GPIO device's lines, which are not one value, and for any packet
    /// that does not read as what the attachment sends or takes: bytes
    /// that are wrong are what says they are, and a number made of them
    /// would hide it.
    ///
    /// # Arguments
    ///
    /// * `sent` - Whether the device sent the packet, rather than was sent
    ///            it.
    /// * `data` - The packet's bytes.
    ///
    /// # Returns
    ///
    /// What the panel shows, or `None` for the bytes.
    pub fn shown(&self, sent: bool, data: &[u8]) -> Option<String> {
        match self {
            Attachment::Reports { reading, .. } if sent => {
                reading_shown(reading, data)
            }
            Attachment::Signals {
                basic: Some(basic), ..
            }
            | Attachment::Drives {
                basic: Some(basic), ..
            } => {
                let slot = typed::slot_of_bytes(*basic, data).ok()?;
                let mut out = String::new();
                typed::write_text(*basic, slot, &mut out);
                Some(out)
            }
            Attachment::Signals { world, place, .. }
            | Attachment::Streams { world, place, .. }
                if sent =>
            {
                world.terminal_of(*place).said(data)
            }
            Attachment::Drives { unit, .. } if !sent => {
                driven_shown(*unit, data)
            }
            // Each axis's value, in the node's order, as the vehicle reads
            // them.
            Attachment::Axes { axes, .. }
                if sent && data.len() == axes.len() * 4 =>
            {
                Some(
                    data.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|four| i32::from_be_bytes(*four).to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                )
            }
            _ => None,
        }
    }

    /// Takes what the vehicle sent a driven part, at a simulated time: it is
    /// kept as the latest, and the world's input is driven to it if the
    /// part is enabled. Nothing for any other attachment.
    ///
    /// # Arguments
    ///
    /// * `value`   - What it was sent, as the value to drive to: one for on
    ///               and nought for off, for a decision.
    /// * `seconds` - The simulated time, as [`World::drive_at`] takes it.
    pub fn sent_at(&self, value: f64, seconds: f64) {
        let Attachment::Drives {
            world,
            place,
            power,
            ..
        } = self
        else {
            return;
        };
        // Held across the drive, so that a press of the panel's button and a
        // decision arriving together leave the input where the later says.
        let mut held = power.held();
        held.latest = Some(value);
        if power.enabled.load(Ordering::SeqCst) && held.applied != value {
            held.applied = value;
            world.drive_at(*place, value, seconds);
        }
    }

    /// Enables or disables a driven part, at a simulated time: disabled, its
    /// input is held at nought; enabled, at the latest it was sent, or
    /// nought if it was sent nothing. Nothing for any other attachment.
    ///
    /// # Arguments
    ///
    /// * `enabled` - Whether it is to be enabled.
    /// * `seconds` - The simulated time, as [`World::drive_at`] takes it.
    pub fn enable_at(&self, enabled: bool, seconds: f64) {
        let Attachment::Drives {
            world,
            place,
            power,
            ..
        } = self
        else {
            return;
        };
        let mut held = power.held();
        power.enabled.store(enabled, Ordering::SeqCst);
        let value = if enabled {
            held.latest.unwrap_or(0.0)
        } else {
            0.0
        };
        // Only a change: the world is not asked anything, and its clock not
        // started, by a part that was off and stays off.
        if held.applied != value {
            held.applied = value;
            world.drive_at(*place, value, seconds);
        }
    }

    /// Enables or disables a driven part now, as its panel's button does:
    /// see [`Attachment::enable_at`].
    ///
    /// # Arguments
    ///
    /// * `enabled` - Whether it is to be enabled.
    pub fn enable(&self, enabled: bool) {
        if let Attachment::Drives { world, .. } = self {
            self.enable_at(enabled, world.seconds(Instant::now()));
        }
    }

    /// Says what a driven part is doing.
    ///
    /// # Returns
    ///
    /// Disabled, or what its input is held at; `None` for any other
    /// attachment.
    pub fn driving(&self) -> Option<Driving> {
        let Attachment::Drives { power, .. } = self else {
            return None;
        };
        let held = power.held();
        Some(if power.enabled.load(Ordering::SeqCst) {
            Driving::At(held.applied)
        } else {
            Driving::Disabled
        })
    }

    /// Says what a driven part is doing in words, for its panel: whether a
    /// heater is heating, off, or disabled and so off. Words, so that the
    /// panel says it in more than a colour.
    ///
    /// The part is named by what it drives. A component's own `on` is the
    /// component -- `heater_1`, a heater -- but any other input is named in
    /// full: a zone's two heaters are its inputs `heater_1` and `heater_2`,
    /// and naming the zone alone, as this once did, gave two panels saying
    /// `zone: heating` and no way to tell which heater either was.
    ///
    /// # Returns
    ///
    /// The part and what it is doing -- `heater_1: heating`,
    /// `zone.heater_2: off` -- or empty for any other attachment.
    pub fn driving_said(&self) -> String {
        let (
            Attachment::Drives {
                world,
                place,
                unit,
                basic,
                power,
            },
            Some(driving),
        ) = (self, self.driving())
        else {
            return String::new();
        };
        let name = world.name_of(*place);
        let part = name.strip_suffix(".on").unwrap_or(&name);
        let doing = match (driving, unit, basic) {
            (Driving::Disabled, _, _) => "disabled, so off".to_string(),
            (Driving::At(slot), _, Some(basic)) => {
                let mut out = "at ".to_string();
                typed::write_text(*basic, slot, &mut out);
                out
            }
            (Driving::At(value), None, None) if value > 0.5 => {
                if power.heater { "heating" } else { "on" }.to_string()
            }
            (Driving::At(_), None, None) => "off".to_string(),
            (Driving::At(value), Some(unit), None) => {
                format!("at {value} {}", unit.symbol())
            }
        };
        format!("{part}: {doing}")
    }

    /// Says whether it drives an input, which a simulated device that sends
    /// nothing asks.
    pub fn drives(&self) -> bool {
        matches!(self, Attachment::Drives { .. })
    }

    /// What a chip's measurements are now, each in its terminal's unit,
    /// written into `into`: made the first time, its names filled in, and
    /// only its values written after.
    ///
    /// # Arguments
    ///
    /// * `into` - Where each measurement's name and value go.
    ///
    /// # Returns
    ///
    /// The simulated time they are at, in seconds; `None`, and `into` left
    /// as it was, for an attachment that is not a chip's.
    pub fn measured(&self, into: &mut Vec<(String, f64)>) -> Option<f64> {
        let Attachment::Measures { world, places } = self else {
            return None;
        };
        let now = Instant::now();
        // The names are written the first time, before the chip's loop
        // starts asking, and only the values after: so a step allocates
        // nothing.
        if into.len() != places.len() {
            *into =
                places.iter().map(|(name, _)| (name.clone(), 0.0)).collect();
        }
        for ((_, value), (_, place)) in into.iter_mut().zip(places) {
            *value = world.read(*place, now);
        }
        Some(world.seconds(now))
    }

    /// What a pulling device's lines are to be now: each high where its
    /// decision is on. Written into `levels`, which its caller made once,
    /// so that asking allocates nothing.
    ///
    /// # Arguments
    ///
    /// * `levels` - One for each line, in the node's order.
    ///
    /// # Returns
    ///
    /// Whether this is a pulling device: for one of any other kind,
    /// `levels` is left as it was.
    pub fn levels(&self, levels: &mut [bool]) -> bool {
        let Attachment::Pulls { world, places } = self else {
            return false;
        };
        let now = Instant::now();
        for (level, place) in levels.iter_mut().zip(places) {
            *level = world.read(*place, now) > 0.5;
        }
        true
    }

    /// What a reporting, signalling or streaming device sends now: its
    /// terminal, read by its sensor, in its encoding; a decision as the text
    /// `1` or `0`; or the next few of its records, whole, which are none
    /// while they are quenched.
    ///
    /// # Returns
    ///
    /// The bytes, or `None` for one that drives.
    pub fn reading(&self) -> Option<Vec<u8>> {
        let now = Instant::now();
        match self {
            Attachment::Reports {
                world,
                place,
                offset,
                reading,
                sensor,
            } => {
                let value = world.read(*place, now) + offset;
                Some(encode(reading, sensor.read(value, world.seconds(now))))
            }
            Attachment::Signals {
                world,
                place,
                said,
                basic,
            } => {
                let value = world.read(*place, now);
                said.store(value.to_bits(), Ordering::Relaxed);
                Some(match basic {
                    Some(basic) => {
                        let mut out = [0u8; typed::MOST_BYTES];
                        let n = typed::write_bytes(*basic, value, &mut out);
                        out[..n].to_vec()
                    }
                    None => if value > 0.5 { b"1" } else { b"0" }.to_vec(),
                })
            }
            Attachment::Streams { world, place, next } => {
                let mut out = Vec::new();
                let from = next.load(Ordering::Relaxed);
                let total = world.records(
                    *place,
                    from,
                    tcsprotocol::node::physical::lander::STARS_IN_A_PACKET,
                    now,
                    &mut out,
                );
                if total > 0 {
                    let sent = out.len()
                        / tcsprotocol::node::physical::lander::STAR_RECORD;
                    next.store((from + sent) % total, Ordering::Relaxed);
                }
                Some(out)
            }
            // Four bytes an axis, most significant first, as tcspecial
            // reads an event device's axes: what a device at a sim_address
            // sends in the dummy device's place.
            Attachment::Axes { axes, .. } => {
                let mut at = vec![0i32; axes.len()];
                self.positions(&mut at);
                Some(at.iter().flat_map(|value| value.to_be_bytes()).collect())
            }
            Attachment::Drives { .. }
            | Attachment::Pulls { .. }
            | Attachment::Measures { .. } => None,
        }
    }

    /// Says where an event device's axes are now: each its output, held
    /// within minus one and one, scaled to the axis's range, minus one its
    /// least value and one its greatest, and rounded to the nearest whole
    /// number.
    ///
    /// # Arguments
    ///
    /// * `into` - Filled with each axis's value, in the node's order: as
    ///            many as it has room for.
    ///
    /// # Returns
    ///
    /// Whether this is an event device's attachment; `into` is untouched
    /// otherwise.
    pub fn positions(&self, into: &mut [i32]) -> bool {
        let Attachment::Axes { world, axes } = self else {
            return false;
        };
        let now = Instant::now();
        for (value, &(place, least, most)) in into.iter_mut().zip(axes) {
            *value = scaled(world.read(place, now), least, most);
        }
        true
    }

    /// Has a device woken when the world can have changed what it signals
    /// or what its lines are pulled to: see [`World::wakes`]. One of any
    /// other kind goes by its own pace, and is not.
    ///
    /// # Arguments
    ///
    /// * `running` - What wakes the device.
    pub fn wakes(&self, running: &Arc<Running>) {
        if let Attachment::Signals { world, .. }
        | Attachment::Pulls { world, .. } = self
        {
            world.wakes(running);
        }
    }

    /// Says when the world foresees that what a device signals, or what its
    /// lines are pulled to, can change.
    ///
    /// # Returns
    ///
    /// The moment, or `None` where it foresees none, and for a device of any
    /// other kind.
    pub fn next_change(&self) -> Option<Instant> {
        match self {
            Attachment::Signals { world, .. }
            | Attachment::Pulls { world, .. } => world.next_event(),
            _ => None,
        }
    }

    /// Says whether a signalling device's decision is another than it last
    /// said, or last noticed: see [`Attachment::notice`].
    ///
    /// # Returns
    ///
    /// Whether it is; false for a device of any other kind.
    pub fn has_changed(&self) -> bool {
        let Attachment::Signals {
            world, place, said, ..
        } = self
        else {
            return false;
        };
        // By the bits: a control's value is held as its bits, which may be
        // a NaN's, and a NaN is never equal to itself.
        world.read(*place, Instant::now()).to_bits()
            != said.load(Ordering::Relaxed)
    }

    /// Takes a signalling device's decision as it is now for what it last
    /// said, whether or not a packet goes to say it.
    pub fn notice(&self) {
        if let Attachment::Signals {
            world, place, said, ..
        } = self
        {
            let is = world.read(*place, Instant::now());
            said.store(is.to_bits(), Ordering::Relaxed);
        }
    }
}

/// A number as a panel shows it: the shortest decimal that is the number,
/// once rounded to twelve significant figures, so that a count times a
/// scale that is not exact in binary -- three thousandths, say -- reads as
/// it was meant rather than with a tail of noise.
///
/// # Arguments
///
/// * `number` - The number.
///
/// # Returns
///
/// Its text.
fn number_shown(number: f64) -> String {
    let rounded = format!("{number:.11e}").parse().unwrap_or(number);
    tcsprotocol::node::vehicle::compute::as_text(rounded)
}

/// A sensor's reading as a panel shows it: the counts read in the
/// conversion's format, scaled and offset to the value the vehicle makes of
/// them, with its unit.
///
/// # Arguments
///
/// * `reading` - The conversion the readings go to.
/// * `data`    - The reading's bytes.
///
/// # Returns
///
/// The value and its unit, or `None` where the bytes are not one reading
/// in the format.
fn reading_shown(reading: &ToValueParams, data: &[u8]) -> Option<String> {
    let counts = reading.format.counts(data).ok()?;
    let value = counts * reading.scale + reading.offset;
    Some(format!("{} {}", number_shown(value), reading.unit))
}

/// What the vehicle sent a driven part, as a panel shows it: a value as the
/// number it is, with its unit, or a decision or the lines' bits as the
/// whole number it is, as [`driven`] reads them.
///
/// # Arguments
///
/// * `unit` - The unit of the value the part takes, or `None` where it
///            takes a whole number.
/// * `data` - What the vehicle sent.
///
/// # Returns
///
/// The number, with its unit for a value, or `None` where the bytes are
/// not what the part takes.
fn driven_shown(unit: Option<Unit>, data: &[u8]) -> Option<String> {
    match unit {
        Some(unit) => {
            let value = from_value(data, unit, "what was sent").ok()?;
            Some(format!("{} {unit}", number_shown(value)))
        }
        None if !data.is_empty() && data.len() <= 8 => {
            let mut bytes = [0u8; 8];
            bytes[8 - data.len()..].copy_from_slice(data);
            Some(u64::from_be_bytes(bytes).to_string())
        }
        None => None,
    }
}

/// Scales a ratio from minus one to one to an axis's range, holding it
/// within the range: minus one is the least value, one the greatest, and
/// nought the middle, rounded to the nearest whole number.
///
/// # Arguments
///
/// * `ratio` - Where the stick is, from minus one to one.
/// * `least` - The axis's least value.
/// * `most`  - Its greatest.
///
/// # Returns
///
/// The axis's value.
pub fn scaled(ratio: f64, least: i32, most: i32) -> i32 {
    let ratio = if ratio.is_nan() {
        0.0
    } else {
        ratio.clamp(-1.0, 1.0)
    };
    let (least, most) = (f64::from(least), f64::from(most));
    // Within the range, which a whole number of 32 bits holds.
    (least + (ratio + 1.0) / 2.0 * (most - least)).round() as i32
}

/// Tells the world what the vehicle just drove this device to, if it
/// drives an input.
///
/// What arrives at a heater is a whole number, most significant byte first:
/// what a set of discrete lines was driven to, or a thermostat's decision, 1
/// or 0, as the type it sends. It is passed to the world as that number, and
/// what is driven reads it -- a thermal mass's heater is on when it is not
/// nought. What arrives at an engine's throttle is a value, four bytes of a
/// count of its unit's steps, as every value on a link is. Anything else is
/// left alone rather than guessed at -- a simulated device sent something that
/// is not what its input takes is a configuration pointing the wrong link at
/// it, and a simulator that read it as "off" would hide that by behaving
/// plausibly.
///
/// Nothing at all for a device that drives nothing: the caller does not
/// have to ask first.
///
/// # Arguments
///
/// * `attachment` - What the device is to the world, if anything.
/// * `which`      - The device's name, for a complaint.
/// * `data`       - What the vehicle sent it.
pub fn driven(attachment: &Option<Attachment>, which: &str, data: &[u8]) {
    let Some(
        driving @ Attachment::Drives {
            world,
            place,
            unit,
            basic,
            ..
        },
    ) = attachment
    else {
        return;
    };
    let now = Instant::now();
    let value = match (unit, basic) {
        (_, Some(basic)) => typed::slot_of_bytes(*basic, data).map_err(|why| {
            format!("{which} was sent what is not a {basic}: {why}")
        }),
        (Some(unit), None) => from_value(data, *unit, which),
        (None, None) if !data.is_empty() && data.len() <= 8 => {
            let mut bytes = [0u8; 8];
            bytes[8 - data.len()..].copy_from_slice(data);
            Ok(u64::from_be_bytes(bytes) as f64)
        }
        (None, None) => Err(format!(
            "{which} was sent {} bytes, which are not a whole number: a \
             heater is driven with one of up to eight bytes",
            data.len()
        )),
    };
    match value {
        Ok(value) => driving.sent_at(value, world.seconds(now)),
        Err(why) => eprintln!("{why}, and drives {}", world.name_of(*place)),
    }
}

/// Encodes a value as the bytes a sensor of this encoding would send.
///
/// The inverse of what a conversion does: it reads counts and answers
/// `counts * scale + offset`, so this takes the value back to counts and
/// lays them out in the format the conversion expects.
///
/// Rounded to the nearest count, which is a real sensor's quantisation and
/// worth having in a simulation: the example's parts are a sixteenth of a
/// kelvin and eight thousandths, so a loop that only worked on exact
/// temperatures would be a loop that does not work.
///
/// A value outside what the format can hold is clamped to its ends rather
/// than wrapped. A wrapped count is a sensor reporting the other end of its
/// range, which is a reading an operator would act on; a clamped one is a
/// sensor at the end of its range, which is what a real part does.
///
/// # Arguments
///
/// * `reading` - The conversion the readings go to, which gives the
///               format, scale and offset.
/// * `value`   - The value, in the conversion's unit.
///
/// # Returns
///
/// The sensor's bytes, as many as the format says.
pub fn encode(reading: &ToValueParams, value: f64) -> Vec<u8> {
    let counts = ((value - reading.offset) / reading.scale).round();
    match reading.format {
        Format::I16Be => {
            let held = counts.clamp(i16::MIN as f64, i16::MAX as f64) as i16;
            held.to_be_bytes().to_vec()
        }
        Format::I16Le => {
            let held = counts.clamp(i16::MIN as f64, i16::MAX as f64) as i16;
            held.to_le_bytes().to_vec()
        }
        Format::U16Be => {
            let held = counts.clamp(0.0, u16::MAX as f64) as u16;
            held.to_be_bytes().to_vec()
        }
        Format::U24Be => {
            let held = counts.clamp(0.0, 0xFF_FFFF as f64) as u32;
            held.to_be_bytes()[1..].to_vec()
        }
        Format::U8 => vec![counts.clamp(0.0, u8::MAX as f64) as u8],
        Format::I8 => {
            let held = counts.clamp(i8::MIN as f64, i8::MAX as f64) as i8;
            held.to_be_bytes().to_vec()
        }
        Format::I32Be => {
            let held = counts.clamp(i32::MIN as f64, i32::MAX as f64) as i32;
            held.to_be_bytes().to_vec()
        }
        Format::U32Be => {
            let held = counts.clamp(0.0, u32::MAX as f64) as u32;
            held.to_be_bytes().to_vec()
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::device::{DeviceConfig, DeviceProtocol, SimulatedDevice};
    use tcsos::sync::atomic::AtomicU32;
    use tcsos::time::Duration;
    use tcsprotocol::node::physical::terminal::At;
    use tcsprotocol::node::physical::WorldSection;
    use tcsprotocol::sim_config::SensorErrors;
    use tcsprotocol::unit::Unit;

    /// Reads a model's components and connections, written as they would be
    /// at the left margin, as the physical model of a world whose ambient
    /// temperature is 283.15 K.
    ///
    /// # Arguments
    ///
    /// * `text` - The physical section's value.
    ///
    /// # Returns
    ///
    /// The world.
    ///
    /// # Errors
    ///
    /// What the reader says of it.
    pub(crate) fn parsed(
        text: &str,
    ) -> tcsprotocol::error::TcsResult<WorldSection> {
        let physical: String =
            text.lines().map(|line| format!("  {line}\n")).collect();
        WorldSection::parse(&format!(
            "ambient_temp: \"283.15 K\"\nphysical:\n{physical}"
        ))
    }

    /// A model of the thermostat example's shape with bigger heaters: two of
    /// three kelvin a second each on the zone, which is ten kelvin below a
    /// setpoint of 293.15 and loses the difference with a fifty second
    /// constant.
    pub(crate) const ZONE: &str = "components:
  - type heater:
      - component: heater_1
        power: \"60 W\"
        voltage: \"28 V\"
      - component: heater_2
        power: \"60 W\"
        voltage: \"28 V\"
  - type thermal_mass:
      - component: zone
        capacity: \"20 J/K\"
        time_constant: 50 s
connections:
  - from: heater_1.heat
    to: zone.heat
  - from: heater_2.heat
    to: zone.heat
";

    /// The world of [`ZONE`], keeping pace with the wall clock from now,
    /// and a terminal of it by name.
    ///
    /// # Returns
    ///
    /// The world, and what finds a terminal of it from its name, such as
    /// `zone.temperature`.
    pub(crate) fn zone_world() -> (Arc<World>, impl Fn(&str) -> Place) {
        let model = parsed(ZONE)
            .expect("the model parses")
            .resolve()
            .expect("it resolves");
        let world = Arc::new(World::new(
            &model,
            clock::Clock::keeping_pace(Instant::now()),
            0,
        ));
        let place = move |name: &str| {
            model
                .find(&At::parse("test", name).expect("a terminal"))
                .expect("the model has it")
                .0
        };
        (world, place)
    }

    /// The battery example's power model, with its orbit shortened to a
    /// hundred seconds, forty of them in shadow, and a battery of a
    /// hundredth of an ampere-hour, so that a test sees it fill and drain.
    const POWER: &str = "components:
  - type battery:
      - component: battery
        capacity: \"0.01 Ah\"
        charge: \"0.5\"
        empty: \"24 V\"
        full: \"32 V\"
        resistance: \"0.1 ohm\"
  - type bus:
      - component: bus
  - type load:
      - component: avionics
        current: \"2 A\"
      - component: science
        current: \"2 A\"
  - type solar_array:
      - component: array
        current: \"7 A\"
  - type sun:
      - component: sun
        eclipse: \"0.4\"
        period: 100 s
connections:
  - { from: sun.light, to: array.light }
  - { from: array.current, to: bus.supply }
  - { from: avionics.current, to: bus.demand }
  - { from: science.current, to: bus.demand }
  - { from: bus.current, to: battery.offered }
";

    /// The world of a model, keeping pace with the wall clock from now,
    /// and a terminal of it by name.
    ///
    /// # Arguments
    ///
    /// * `text` - The model.
    ///
    /// # Returns
    ///
    /// The world, and what finds a terminal of it from its name.
    pub(crate) fn world_of(text: &str) -> (Arc<World>, impl Fn(&str) -> Place) {
        let model = parsed(text)
            .expect("the model parses")
            .resolve()
            .expect("it resolves");
        let world = Arc::new(World::new(
            &model,
            clock::Clock::keeping_pace(Instant::now()),
            0,
        ));
        let place = move |name: &str| {
            model
                .find(&At::parse("test", name).expect("a terminal"))
                .expect("the model has it")
                .0
        };
        (world, place)
    }

    /// Through an orbit the battery charges in sunlight, is full before the
    /// eclipse and charges no more, discharges in shadow, and has a load
    /// shed from the moment it is driven to be: each change at the moment it
    /// falls, however seldom the world is asked.
    #[test]
    fn a_battery_follows_its_orbit_and_its_loads() {
        let (world, place) = world_of(POWER);
        let (charge, current, volts) = (
            place("battery.charge"),
            place("battery.current"),
            place("battery.voltage"),
        );

        // In sunlight: seven amperes in, four out, three into the battery,
        // whose half of 36 coulombs of room fills in six seconds.
        assert!((world.read_at(current, 1.0) - 3.0).abs() < 1e-12);
        assert!((world.read_at(charge, 3.0) - 0.75).abs() < 1e-12);
        // Asked about once, long after: full at six seconds, and nothing
        // has flowed in since, the charging current being shunted.
        assert_eq!(world.read_at(charge, 59.0), 1.0);
        assert_eq!(world.read_at(current, 59.0), 0.0);
        assert_eq!(world.read_at(volts, 59.0), 32.0);

        // Into shadow at sixty seconds: four amperes out of it.
        assert!((world.read_at(current, 61.0) + 4.0).abs() < 1e-12);
        let after = world.read_at(charge, 64.0);
        assert!((after - (1.0 - 4.0 * 4.0 / 36.0)).abs() < 1e-9, "{after}");

        // Science shed: half the drain, from that moment.
        world.drive_at(place("science.shed"), 1.0, 64.0);
        assert!((world.read_at(current, 65.0) + 2.0).abs() < 1e-12);
        let shed = world.read_at(charge, 68.0);
        assert!((shed - (after - 2.0 * 4.0 / 36.0)).abs() < 1e-9, "{shed}");

        // Out of shadow at a hundred, and charging again.
        assert!((world.read_at(current, 101.0) - 5.0).abs() < 1e-12);
    }

    /// A lander two metres up and falling at one metre a second, its engine
    /// joined and shut.
    const LANDER: &str = "components:
  - type body:
      - component: lander
        altitude: \"2 m\"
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
";

    /// A simulated device waiting on the lander's contact is woken at
    /// touchdown -- the moment the fall reaches the ground, with nothing else
    /// asking the world anything -- and not before.
    #[test]
    fn a_waiting_simulated_device_is_woken_at_touchdown() {
        let started = Instant::now();
        let (world, place) = world_of(LANDER);
        let contact = Attachment::Signals {
            world: world.clone(),
            place: place("lander.contact"),
            said: Arc::new(AtomicU64::new(0)),
            basic: None,
        };
        assert_eq!(contact.reading(), Some(b"0".to_vec()));
        let running = Running::new().expect("a wakeup");
        // Once for each event, of which there is the one.
        while !contact.has_changed() {
            let until = contact.next_change();
            assert!(until.is_some(), "the world foresees the touchdown");
            running.wait_on(tcsos::wait::Source::NONE, until);
        }
        let woken = started.elapsed().as_secs_f64();
        // 2 - t - 0.81 t^2 = 0.
        let landed = (-1.0 + (1.0f64 + 4.0 * 0.81 * 2.0).sqrt()) / 1.62;
        assert!(
            woken >= landed && woken < landed + 0.2,
            "woken at {woken} s, landed at {landed} s"
        );
        assert_eq!(contact.reading(), Some(b"1".to_vec()));
    }

    /// The vehicle's throttle, a value of four bytes, drives the engine,
    /// whose thrust brakes the lander; something that is not a value drives
    /// nothing.
    #[test]
    fn a_value_from_the_vehicle_drives_the_engine() {
        let (world, place) = world_of(LANDER);
        let throttle = Some(Attachment::Drives {
            world: world.clone(),
            place: place("engine.throttle"),
            unit: Some(Unit::Ratio),
            power: Arc::new(Power::new(true, false)),
            basic: None,
        });
        let force = place("engine.force");
        let half =
            tcsprotocol::node::vehicle::compute::value_bytes(0.5, Unit::Ratio)
                .expect("a ratio");
        driven(&throttle, "engine", &half);
        assert!((world.read(force, Instant::now()) - 8000.0).abs() < 1e-6);
        driven(&throttle, "engine", b"1");
        assert!(
            (world.read(force, Instant::now()) - 8000.0).abs() < 1e-6,
            "one byte is not a value, and changes nothing"
        );
    }

    /// Two suns on one array is an array given two lights, which it takes
    /// one of: refused, naming both.
    #[test]
    fn an_input_that_takes_one_output_is_given_one() {
        let text = POWER.replace(
            "connections:\n",
            "      - component: moon\n        period: 100 s\n        \
             eclipse: \"0.5\"\nconnections:\n  - { from: moon.light, to: \
             array.light }\n",
        );
        let problems = parsed(&text).expect("parses").problems();
        assert!(
            problems.iter().any(|p| p
                .why
                .contains("array.light takes one output, and is given")),
            "{problems:?}"
        );
    }

    /// Heaters joined to a zone warm it, two twice as fast, and the same
    /// heater driven on twice is one heater.
    #[test]
    fn heaters_warm_their_zone_and_count_once_each() {
        let (world, place) = zone_world();
        let (on_1, on_2) = (place("heater_1.on"), place("heater_2.on"));
        let temperature = place("zone.temperature");
        let warmed = |from: f64| {
            let before = world.read_at(temperature, from);
            world.read_at(temperature, from + 0.01) - before
        };

        // At the environment, where there is nothing to lose, one heater
        // gains very nearly its three kelvin a second.
        world.drive_at(on_1, 1.0, 0.0);
        assert!((warmed(0.0) / 0.01 - 3.0).abs() < 0.01);
        // Driven on again, which a vehicle does on every sample: still one.
        world.drive_at(on_1, 1.0, 0.01);
        assert!((warmed(0.01) / 0.01 - 3.0).abs() < 0.01);
        world.drive_at(on_2, 1.0, 0.02);
        assert!((warmed(0.02) / 0.01 - 6.0).abs() < 0.02);
        world.drive_at(on_1, 0.0, 0.03);
        world.drive_at(on_2, 0.0, 0.03);
        assert!(warmed(0.03) < 0.0, "off, it cools");
    }

    /// A heater disabled in its panel stays off whatever it is sent, and
    /// keeps the latest it was sent; enabled, it takes that at once, and
    /// disabled again it goes off at once. Its panel says which, in words.
    #[test]
    fn a_disabled_heater_stays_off_and_takes_the_latest_when_enabled() {
        let (world, place) = zone_world();
        let heat = place("heater_1.heat");
        let heater = Attachment::Drives {
            world: world.clone(),
            place: place("heater_1.on"),
            unit: None,
            power: Arc::new(Power::new(false, true)),
            basic: None,
        };
        let heating = |at: f64| world.read_at(heat, at) > 0.0;
        assert_eq!(heater.driving(), Some(Driving::Disabled));
        assert_eq!(heater.driving_said(), "heater_1: disabled, so off");

        // Sent on, and off, and on again while disabled: nothing heats.
        for (at, value) in [(1.0, 1.0), (2.0, 0.0), (3.0, 1.0)] {
            heater.sent_at(value, at);
            assert!(!heating(at + 0.5), "disabled, at {at}");
        }

        // Enabled, it takes the last of those at once.
        heater.enable_at(true, 4.0);
        assert!(heating(4.1), "the latest, on, at once");
        assert_eq!(heater.driving(), Some(Driving::At(1.0)));
        assert_eq!(heater.driving_said(), "heater_1: heating");
        heater.sent_at(0.0, 5.0);
        assert!(!heating(5.1));
        assert_eq!(heater.driving_said(), "heater_1: off");
        heater.sent_at(1.0, 6.0);
        assert!(heating(6.1));

        // Disabled while on, it goes off at once.
        heater.enable_at(false, 7.0);
        assert!(!heating(7.1), "disabled while heating");

        // One never sent anything stays off when enabled.
        let other = Attachment::Drives {
            world: world.clone(),
            place: place("heater_2.on"),
            unit: None,
            power: Arc::new(Power::new(false, true)),
            basic: None,
        };
        other.enable_at(true, 8.0);
        assert!(world.read_at(place("heater_2.heat"), 8.1) == 0.0);
        assert_eq!(other.driving_said(), "heater_2: off");
    }

    /// The device's flag and the heater's power are one: the panel's
    /// button, through `SimulatedDevice::send`, powers the heater, and a
    /// decision arriving over its socket is held off while it is disabled.
    #[test]
    fn a_heaters_panel_button_is_its_power() {
        let (world, place) = zone_world();
        let heat = place("heater_1.heat");
        let power = Arc::new(Power::new(false, true));
        let attachment = Attachment::Drives {
            world: world.clone(),
            place: place("heater_1.on"),
            unit: None,
            power: power.clone(),
            basic: None,
        };
        let mut config = attached(
            "heaters_1",
            tcs_testing::free(),
            1,
            20,
            attachment.clone(),
        );
        config.sending = power.enabled_flag();
        let device = SimulatedDevice::new(config);
        let attachment = Some(attachment);

        driven(&attachment, "heaters_1", &[1]);
        assert_eq!(
            attachment.as_ref().and_then(Attachment::driving),
            Some(Driving::Disabled)
        );
        assert_eq!(world.read(heat, Instant::now()), 0.0);
        device.send(true);
        assert!(world.read(heat, Instant::now()) > 0.0, "on at once");
        assert_eq!(device.driving_said(), "heater_1: heating");
        device.send(false);
        assert_eq!(world.read(heat, Instant::now()), 0.0, "off at once");
        assert_eq!(device.driving_said(), "heater_1: disabled, so off");
    }

    /// A heater switched on halfway through an interval warms its zone for
    /// half of it, however the interval is asked about.
    #[test]
    fn a_heater_warms_from_the_moment_it_is_switched() {
        let at = |reads: u32| {
            let (world, place) = zone_world();
            let temperature = place("zone.temperature");
            world.drive_at(place("heater_1.on"), 1.0, 5.0);
            for i in 1..=reads {
                world.read_at(
                    temperature,
                    10.0 * f64::from(i) / f64::from(reads),
                );
            }
            world.read_at(temperature, 10.0)
        };
        // Five seconds at three a second against a fifty second constant.
        let rest = 283.15 + 3.0 * 50.0;
        let exact = rest + (283.15 - rest) * (-5.0f64 / 50.0).exp();
        for reads in [1, 7, 1000] {
            assert!((at(reads) - exact).abs() < 1e-9, "{reads} reads");
        }
    }

    /// A temperature encodes as the bytes the vehicle reads it back from.
    ///
    /// Against two formats and scales, two bytes and three: this is the one piece of arithmetic in the simulator whose answer
    /// another program checks, so what it is held to is the round trip.
    #[test]
    fn a_value_encodes_as_the_bytes_the_vehicle_reads_back() {
        let parts = [
            // Two bytes, a sixteenth of a kelvin a count, above freezing.
            ToValueParams {
                format: Format::I16Be,
                scale: 0.0625,
                offset: 273.15,
                unit: Unit::Kelvin,
            },
            // Three bytes, eight thousandths of a kelvin, an offset of its
            // own.
            ToValueParams {
                format: Format::U24Be,
                scale: 0.0078,
                offset: 255.37,
                unit: Unit::Kelvin,
            },
        ];

        for reading in parts {
            for kelvin in [283.15, 291.15, 293.15, 295.15, 300.0] {
                let bytes = encode(&reading, kelvin);
                let back = reading.format.counts(&bytes).expect("counts")
                    * reading.scale
                    + reading.offset;
                // Within half a count, which is the sensor's quantisation
                // and not an error in the arithmetic.
                assert!(
                    (back - kelvin).abs() <= reading.scale / 2.0 + 1e-9,
                    "{kelvin} K encoded as {bytes:?} reads back as {back}"
                );
            }
        }

        // And a value the format cannot hold is clamped, not wrapped: a
        // wrapped count is a sensor reporting the other end of its range.
        let part = ToValueParams {
            format: Format::U16Be,
            scale: 1.0,
            offset: 0.0,
            unit: Unit::Kelvin,
        };
        assert_eq!(encode(&part, -50.0), vec![0x00, 0x00]);
        assert_eq!(encode(&part, 1e9), vec![0xFF, 0xFF]);
    }

    /// Configures a simulated device of the thermostat example, joined to
    /// the world.
    ///
    /// # Arguments
    ///
    /// * `name`       - The device's name.
    /// * `at`         - The loopback UDP port it uses.
    /// * `bytes`      - Its packet size, and its segment size too.
    /// * `every`      - The packet interval in ms: for a sensor how often it
    ///                  reports, and for a heater, which sends nothing,
    ///                  nothing.
    /// * `attachment` - What it is to the world.
    ///
    /// # Returns
    ///
    /// Its configuration, sending from the start.
    fn attached(
        name: &str,
        at: u16,
        bytes: u32,
        every: u32,
        attachment: Attachment,
    ) -> DeviceConfig {
        DeviceConfig {
            depends: None,
            attachment: Some(attachment),
            chip: None,
            thermostats: Vec::new(),
            name: name.to_string(),
            protocol: DeviceProtocol::Udp,
            address: "127.0.0.1".to_string(),
            port: at,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered: false,
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(bytes)),
            segment_size: Arc::new(AtomicU32::new(bytes)),
            packet_interval_ms: Arc::new(AtomicU32::new(every)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            polling_interval: None,
            evdev: None,
            usb: None,
        }
    }

    /// The example's thermostat, as the vehicle's own nodes would decide it.
    ///
    /// The median of the three readings, and a heat decision that turns on
    /// below the band and off above it -- `vote` and `thermostat`, whose own
    /// arithmetic is tested where it lives. Here they play the
    /// vehicle, so that what is tested is the loop: the world, the encoding,
    /// the two links and the heaters.
    ///
    /// # Arguments
    ///
    /// * `readings` - The sensors' latest temperatures, in kelvin.
    /// * `heating`  - Whether the heaters are on now, which is kept inside
    ///                the band.
    ///
    /// # Returns
    ///
    /// Whether the heaters are to be on.
    ///
    /// # Panics
    ///
    /// If a reading is NaN, or there are none.
    fn decide(readings: &[f64], heating: bool) -> bool {
        let mut sorted = readings.to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).expect("no NaN temperatures"));
        let voted = sorted[sorted.len() / 2];
        match voted {
            t if t < SETPOINT - HALF_BAND => true,
            t if t > SETPOINT + HALF_BAND => false,
            _ => heating,
        }
    }

    const SETPOINT: f64 = 293.15;
    const HALF_BAND: f64 = 2.0;
    /// The example's sample rate: how often each sensor reports.
    const SAMPLE_MS: u32 = 100;
    /// A heater's packet interval: an hour, since it is to act on a decision
    /// as it arrives and never to look for one, which in an hour it would
    /// not do within the test.
    const HEATER_MS: u32 = 3_600_000;
    /// What each heater adds, in kelvin a second: sixty watts on twenty
    /// joules a kelvin.
    const HEATER_RATE: f64 = 3.0;

    /// The loop closes: the zone the sensors report is warmed by what the
    /// vehicle decided, the band is held, and a lost decision is corrected.
    ///
    /// Everything here is the real thing but the vehicle: three simulated
    /// sensors and two simulated heaters, each a device thread of its own
    /// sending and receiving over real sockets, joined to one world. The
    /// vehicle's part is [`decide`], which is what its `vote` and
    /// `thermostat` nodes come to.
    ///
    /// It is the one test that can fail for a reason outside this file -- a
    /// loaded machine delays a packet, and a late sample is a late decision
    /// -- so what it holds is the shape of the answer and not a trajectory:
    /// the zone starts cold, reaches the band, and from then on stays inside
    /// it within one sample of heating. A bound of one sample is the
    /// physical: the vehicle cannot switch heaters off between two readings,
    /// so the most it can overshoot by is what they add in the interval it
    /// did not look.
    #[test]
    fn the_heaters_hold_the_zone_in_band_through_a_lost_decision() {
        use tcsos::wait::{wait, Ready, Waitable, Watch};

        let (world, place) = zone_world();
        let temperature = place("zone.temperature");

        // Two encodings, so that what is voted over is readings of one
        // temperature in different formats.
        let two_byte = ToValueParams {
            format: Format::I16Be,
            scale: 0.0625,
            offset: 273.15,
            unit: Unit::Kelvin,
        };
        let three_byte = ToValueParams {
            format: Format::U24Be,
            scale: 0.0078,
            offset: 255.37,
            unit: Unit::Kelvin,
        };

        // The vehicle's end of each sensor link, which is the end that
        // waits: a sensor speaks first and this is where it speaks to.
        let readings = [two_byte, two_byte, three_byte];
        let waiting: Vec<tcsos::net::UdpSocket> = (0..3)
            .map(|_| {
                let socket = tcsos::net::UdpSocket::bind("127.0.0.1:0")
                    .expect("a socket for the vehicle");
                socket.set_nonblocking(true).expect("non-blocking");
                socket
            })
            .collect();

        let mut devices: Vec<SimulatedDevice> = Vec::new();
        for (n, (socket, reading)) in waiting.iter().zip(readings).enumerate() {
            let at = socket.local_addr().expect("its address").port();
            let bytes = if reading.format == Format::U24Be {
                3
            } else {
                2
            };
            let mut sensor = SimulatedDevice::new(attached(
                &format!("temp_{}", n + 1),
                at,
                bytes,
                SAMPLE_MS,
                Attachment::Reports {
                    world: world.clone(),
                    place: temperature,
                    offset: 0.0,
                    reading,
                    sensor: Arc::new(Sensor::new(
                        "sensor",
                        SensorErrors::default(),
                        0,
                    )),
                },
            ));
            sensor.start().expect("a sensor starts");
            devices.push(sensor);
        }

        // And the heaters, which wait to be driven.
        //
        // Each is waited for until it is listening, so that a heater that
        // could not bind says why, and does not show up at the end of this
        // test as a zone that would not warm.
        let heaters = [tcs_testing::free(), tcs_testing::free()];
        for (n, at) in heaters.iter().enumerate() {
            let mut heater = SimulatedDevice::new(attached(
                &format!("heaters_{}", n + 1),
                *at,
                1,
                HEATER_MS,
                Attachment::Drives {
                    world: world.clone(),
                    place: place(&format!("heater_{}.on", n + 1)),
                    unit: None,
                    power: Arc::new(Power::new(true, true)),
                    basic: None,
                },
            ));
            heater.start_and_wait();
            devices.push(heater);
        }

        // The vehicle's end of the heater links: it sends where the file
        // says the heater is, which is what `reaching_endpoint_pair` does
        // aboard.
        let driving = tcsos::net::UdpSocket::bind("127.0.0.1:0")
            .expect("a socket for the vehicle");
        let drive = |on: bool| {
            for at in &heaters {
                let _ = driving.send_to(&[u8::from(on)], ("127.0.0.1", *at));
            }
        };

        // What the vehicle has heard from each sensor, and what it decided.
        let mut latest: Vec<Option<f64>> = vec![None; 3];
        let mut heating = false;
        // Whether the one decision this test throws away has been thrown
        // away yet.
        let mut lost = false;
        let mut reached: Option<Duration> = None;
        let mut lowest = f64::MAX;
        let mut highest = f64::MIN;

        let start = Instant::now();
        // Long enough to climb eight kelvin at six a second and then to be
        // watched holding the band for a while after it has.
        let watch = Duration::from_secs(4);
        let mut sensors: Vec<Watch> = waiting
            .iter()
            .map(|socket| Watch::new(socket.source(), Ready::READ))
            .collect();
        while let Some(left) = watch.checked_sub(start.elapsed()) {
            // Until a sensor reports, or the watch is over.
            wait(&mut sensors, Some(left)).expect("the sensors are waited on");
            let mut arrived = false;
            for (n, (socket, reading)) in
                waiting.iter().zip(&readings).enumerate()
            {
                let mut buffer = [0u8; 64];
                while let Ok(got) = socket.recv(&mut buffer) {
                    if let Ok(counts) = reading.format.counts(&buffer[..got]) {
                        latest[n] =
                            Some(counts * reading.scale + reading.offset);
                        arrived = true;
                    }
                }
            }

            // Decided on every arrival and not on every pass, which is what
            // the vote node does -- and what decides how often the heaters
            // are told anything.
            if !arrived {
                continue;
            }
            if let Some(reported) =
                latest.iter().copied().collect::<Option<Vec<f64>>>()
            {
                // Driven on every sample, which is what the vehicle does:
                // the thermostat node asserts its decision each time a
                // temperature arrives and the devices are held at it.
                //
                // The first word to switch them off is thrown away, as a
                // lost datagram throws one away. That is the failure this
                // arrangement exists for: a decision sent once and left to
                // stand would leave the heaters on with the vehicle
                // believing otherwise, and the zone with no bound on where
                // it goes.
                let want = decide(&reported, heating);
                let switching_off = heating && !want;
                heating = want;
                if switching_off && !lost {
                    lost = true;
                } else {
                    drive(heating);
                }

                let voted = {
                    let mut sorted = reported.clone();
                    sorted.sort_by(|a, b| a.partial_cmp(b).expect("no NaN"));
                    sorted[1]
                };
                if reached.is_none() && voted >= SETPOINT - HALF_BAND {
                    reached = Some(start.elapsed());
                }
                if reached.is_some() {
                    lowest = lowest.min(voted);
                    highest = highest.max(voted);
                }
            }
        }

        for device in &mut devices {
            device.stop();
        }

        // It started cold and the heaters brought it to the band. Six
        // kelvin a second over eight kelvin is under two seconds, and the
        // bound here is loose enough for a loaded machine to be slow at it.
        let reached = reached.unwrap_or_else(|| {
            panic!(
                "the zone never reached the band: it is at {} K, and the \
                 vehicle {} driving the heaters",
                world.read(temperature, Instant::now()),
                if heating { "is" } else { "is not" }
            )
        });
        assert!(
            reached < Duration::from_secs(3),
            "eight kelvin at six a second took {reached:?}"
        );

        // The loss has to have happened, or this test is only the band test
        // under a longer name.
        assert!(
            lost,
            "the heaters were never switched off, so no decision was lost"
        );

        // And from then on it is held, within what the loop cannot help.
        // Two delays make the overshoot here: the vehicle does not see the
        // band crossed until the next sample, and the first word to switch
        // the heaters off was thrown away -- so one more sample of heating
        // before the next assertion corrects it. A tenth of a kelvin on top of that is the
        // scheduler, which is a thirtieth of the interval and not a
        // trajectory this test is holding anybody to.
        let delay = (2 * SAMPLE_MS) as f64 / 1000.0;
        let slack = 2.0 * HEATER_RATE * delay + 0.1;
        assert!(
            highest <= SETPOINT + HALF_BAND + slack,
            "it went {highest} K, over a band ending at {} K",
            SETPOINT + HALF_BAND
        );
        assert!(
            lowest >= SETPOINT - HALF_BAND - slack,
            "it fell to {lowest} K, under a band starting at {} K",
            SETPOINT - HALF_BAND
        );
    }

    /// A panel shows what a device sent or was sent as what it is: a
    /// reading as its value and unit, a signal as its state, what drives a
    /// part as its value or whole number; and the bytes, by `None`, for
    /// anything that does not read as one.
    #[test]
    fn a_panel_shows_a_packet_as_what_it_is() {
        let sixteenths = ToValueParams {
            format: Format::I16Be,
            scale: 0.0625,
            offset: 273.15,
            unit: Unit::Kelvin,
        };
        assert_eq!(
            reading_shown(&sixteenths, &encode(&sixteenths, 293.15)),
            Some("293.15 K".to_string())
        );
        assert_eq!(reading_shown(&sixteenths, &[1, 2, 3]), None);

        let landed = tcsprotocol::node::physical::lander::TERMINALS
            .iter()
            .find(|t| t.name == "landed")
            .expect("a lander's landed");
        assert_eq!(landed.said(b"1"), Some("landed".to_string()));
        assert_eq!(landed.said(b"0"), Some("not landed".to_string()));
        assert_eq!(landed.said(b"yes"), None);

        let throttle =
            tcsprotocol::node::vehicle::compute::as_value(-0.25, Unit::Ratio)
                .expect("a ratio");
        assert_eq!(
            driven_shown(Some(Unit::Ratio), &throttle),
            Some(format!("-0.25 {}", Unit::Ratio))
        );
        assert_eq!(driven_shown(Some(Unit::Ratio), b"1"), None);
        assert_eq!(driven_shown(None, &[1]), Some("1".to_string()));
        assert_eq!(driven_shown(None, &[]), None);

        // Three thousandths a count is not exact in binary, and a panel
        // shows the value meant, not its tail of noise.
        assert_eq!(number_shown(0.1 + 0.2), "0.3");
    }

    /// Two masses joined by a strap, the first warmed by a face square to
    /// the Sun and the second cooled by a radiator facing space: an
    /// experimental and provisional model.
    const LINKED: &str = "components:
  - type sun:
      - component: sun
        distance: \"1 AU\"
  - type thermal_mass:
      - component: box
        capacity: \"1000 J/K\"
        start: \"280 K\"
      - component: panel
        capacity: \"2000 J/K\"
        start: \"300 K\"
  - type thermal_link:
      - component: strap
        between: box, panel
        conductance: \"5 W/K\"
  - type surface:
      - component: window
        at: box
        sun: sun
        facing: sun
        area: \"0.01 m^2\"
        absorptivity: \"0.9\"
        emissivity: \"0.9\"
      - component: radiator
        at: panel
        facing: space
        area: \"1 m^2\"
        absorptivity: \"0.1\"
        emissivity: \"0.8\"
        reference: \"300 K\"
connections: []
";

    /// A network's masses move together, exactly: as a fine step by step
    /// integration of the same equations has them, the same whether the
    /// world is asked once or every second, and settling where the heat in
    /// balances the heat out.
    #[test]
    fn linked_masses_are_advanced_together_exactly() {
        tcsprotocol::node::physical::provisional::allow_on_this_thread();
        let (world, place) = world_of(LINKED);
        let (boxed, panel) =
            (place("box.temperature"), place("panel.temperature"));

        // What the model is, by hand: the window's 0.9 of 1361 W/m² on a
        // hundredth of a square metre, and, it facing the Sun, it also
        // radiates, linearised at the 293.15 K a surface takes unstated.
        let sigma = tcsprotocol::node::physical::bodies::STEFAN_BOLTZMANN;
        let line = |e: f64, a: f64, tr: f64| {
            (
                4.0 * e * sigma * a * tr.powi(3),
                3.0 * e * sigma * a * tr.powi(4),
            )
        };
        let (kw, rw) = line(0.9, 0.01, 293.15);
        let (kr, rr) = line(0.8, 1.0, 300.0);
        let sun = 0.9 * 0.01 * 1361.0;
        let (g, ca, cb) = (5.0, 1000.0, 2000.0);
        let rate = |a: f64, b: f64| {
            (
                (sun + rw - kw * a - g * (a - b)) / ca,
                (rr - kr * b - g * (b - a)) / cb,
            )
        };
        let (mut a, mut b) = (280.0, 300.0);
        let step = 0.001;
        for _ in 0..(300.0 / step) as usize {
            // Second order, which is well inside the tolerance here.
            let (da, db) = rate(a, b);
            let (ea, eb) = rate(a + da * step / 2.0, b + db * step / 2.0);
            a += ea * step;
            b += eb * step;
        }
        let at = world.read_at(boxed, 300.0);
        assert!((at - a).abs() < 1e-6, "box {at}, stepped {a}");
        assert!((world.read_at(panel, 300.0) - b).abs() < 1e-6);

        // Asked every second instead: the same.
        let (often, place) = world_of(LINKED);
        for t in 1..=300 {
            often.read_at(place("box.temperature"), f64::from(t));
        }
        let again = often.read_at(place("box.temperature"), 300.0);
        assert!((again - at).abs() < 1e-9, "{again} against {at}");

        // Settled: everything the window takes in leaves by the radiator.
        let det = (kw + g) * (kr + g) - g * g;
        let settled_a = ((sun + rw) * (kr + g) + g * rr) / det;
        let settled_b = ((kw + g) * rr + g * (sun + rw)) / det;
        let late = world.read_at(boxed, 1e6);
        assert!(
            (late - settled_a).abs() < 1e-6,
            "{late} against {settled_a}"
        );
        assert!((world.read_at(panel, 1e6) - settled_b).abs() < 1e-6);
    }

    /// A plate under a low Earth orbit, facing down: warmed by the Earth's
    /// infrared all the way round and by the sunlight it reflects over its
    /// day side, as a step by step integration worked out apart from the
    /// solver has it.
    #[test]
    fn a_face_looking_down_takes_the_body_light_and_heat() {
        tcsprotocol::node::physical::provisional::allow_on_this_thread();
        let (world, place) = world_of(
            "components:
  - type sun:
      - component: sun
        body: earth
        altitude: \"400 km\"
        beta: \"0 deg\"
  - type thermal_mass:
      - component: plate
        capacity: \"500 J/K\"
        start: \"250 K\"
  - type surface:
      - component: underside
        at: plate
        sun: sun
        facing: nadir
        area: \"1 m^2\"
        absorptivity: \"0.3\"
        emissivity: \"0.85\"
        reference: \"260 K\"
connections: []
",
        );
        let plate = place("plate.temperature");

        let earth = tcsprotocol::node::physical::bodies::body("earth")
            .expect("the table has the Earth");
        let sigma = tcsprotocol::node::physical::bodies::STEFAN_BOLTZMANN;
        let (r, h) = (earth.radius, 400e3);
        let period =
            std::f64::consts::TAU * ((r + h).powi(3) / earth.mu).sqrt();
        let eclipse = ((h * h + 2.0 * r * h).sqrt() / (r + h)).acos()
            / std::f64::consts::PI;
        let view = (r / (r + h)).powi(2);
        let infrared = 0.85 * view * earth.infrared(1.0);
        let reflected = 0.3 * view * 1361.0 * earth.albedo;
        let (k, returned) = (
            4.0 * 0.85 * sigma * 260f64.powi(3),
            3.0 * 0.85 * sigma * 260f64.powi(4),
        );
        // Reflected light is strongest over the point beneath the Sun, half
        // way through the sunlit arc, and nought over the night side.
        let rate = |t: f64, temp: f64| {
            let angle = std::f64::consts::TAU * t / period
                - std::f64::consts::PI * (1.0 - eclipse);
            (infrared + reflected * angle.cos().max(0.0) + returned - k * temp)
                / 500.0
        };
        let mut temp = 250.0;
        let step = 0.01;
        let mut t = 0.0;
        while t < 2.0 * period - step / 2.0 {
            let a = rate(t, temp);
            let b = rate(t + step / 2.0, temp + a * step / 2.0);
            temp += b * step;
            t += step;
        }
        let at = world.read_at(plate, t);
        assert!((at - temp).abs() < 1e-3, "plate {at}, stepped {temp}");
    }

    /// A structure in orbit, held fixed among the stars, comes out as a
    /// step by step integration of its seven masses says, the light on
    /// each face worked out here with vectors: each face's sunlight, the
    /// Earth's heat and the light it reflects -- the product of two cut
    /// waves -- and solar cells carrying part of what they take away.
    #[test]
    fn a_structure_in_orbit_is_advanced_as_its_masses_say() {
        use tcsprotocol::node::physical::bodies::{body, STEFAN_BOLTZMANN};
        use tcsprotocol::node::physical::coating::coating;
        use tcsprotocol::node::physical::surface::AXES;
        tcsprotocol::node::physical::provisional::allow_on_this_thread();
        let (world, place) = world_of(
            "components:
  - type sun:
      - component: sun
        body: earth
        altitude: \"400 km\"
        beta: \"30 deg\"
  - type structure:
      - component: bus
        size: \"1 m, 2 m, 1.5 m\"
        attitude: inertial
        sun: sun
        start: \"280 K\"
        reference: \"270 K\"
        panel_capacity: \"3000 J/K/m^2\"
        interior_capacity: \"40000 J/K\"
        conductance: \"2 W/K/m^2\"
        edge_conductance: \"0.5 W/K/m\"
        +x: solar_cells
        -y: black_paint
        others: white_paint
connections: []
",
        );
        let earth = body("earth").expect("the table has the Earth");
        let (r, h, beta) = (earth.radius, 400e3, 30f64.to_radians());
        let period =
            std::f64::consts::TAU * ((r + h).powi(3) / earth.mu).sqrt();
        let eclipse = ((h * h + 2.0 * r * h).sqrt() / ((r + h) * beta.cos()))
            .acos()
            / std::f64::consts::PI;
        let view = (r / (r + h)).powi(2);
        let size = [1.0, 2.0, 1.5];
        let covered = ["solar_cells", "white_paint", "white_paint"];
        let covered = |n: usize| match n {
            0 => covered[0],
            3 => "black_paint",
            _ => covered[1],
        };
        // Masses: the six panels in the order of AXES, then the interior.
        let mut capacity = [40_000.0; 7];
        let mut g = [[0.0; 7]; 7];
        let mut faces = Vec::new();
        for (n, (_, axis)) in AXES.iter().enumerate() {
            let a = n / 2;
            let area = size[(a + 1) % 3] * size[(a + 2) % 3];
            capacity[n] = 3000.0 * area;
            g[n][6] = 2.0 * area;
            g[6][n] = 2.0 * area;
            for m in 0..6 {
                if m / 2 != a {
                    g[n][m] = 0.5 * size[3 - a - m / 2];
                }
            }
            let c = coating(covered(n)).expect("a coating");
            faces.push((axis.vector(), area, *c));
        }
        let sigma = STEFAN_BOLTZMANN;
        let rate = |t: f64, temp: &[f64; 7]| {
            let theta = std::f64::consts::TAU * t / period
                - std::f64::consts::PI * (1.0 - eclipse);
            let (st, ct) = theta.sin_cos();
            let lit =
                theta.cos() > (std::f64::consts::PI * (1.0 - eclipse)).cos();
            let sun = [beta.cos(), 0.0, beta.sin()];
            let mut d = [0.0; 7];
            for i in 0..7 {
                let mut q = 0.0;
                for j in 0..7 {
                    q += g[i][j] * (temp[j] - temp[i]);
                }
                if i < 6 {
                    let (v, area, c) = faces[i];
                    let e = c.emissivity * sigma * area;
                    q += 3.0 * e * 270f64.powi(4)
                        - 4.0 * e * 270f64.powi(3) * temp[i];
                    let toward = v[0] * sun[0] + v[1] * sun[1] + v[2] * sun[2];
                    if lit {
                        q += c.absorptivity
                            * (1.0 - c.efficiency)
                            * area
                            * 1361.0
                            * toward.max(0.0);
                    }
                    let below = (-(v[0] * ct + v[1] * st)).max(0.0);
                    q += c.emissivity
                        * area
                        * view
                        * earth.infrared(1.0)
                        * below;
                    q += c.absorptivity
                        * area
                        * view
                        * 1361.0
                        * earth.albedo
                        * beta.cos()
                        * ct.max(0.0)
                        * below;
                }
                d[i] = q / capacity[i];
            }
            d
        };
        let mut temp = [280.0; 7];
        let step = 0.05;
        let mut t = 0.0;
        while t < period - step / 2.0 {
            let a = rate(t, &temp);
            let mut mid = temp;
            for i in 0..7 {
                mid[i] += a[i] * step / 2.0;
            }
            let b = rate(t + step / 2.0, &mid);
            for i in 0..7 {
                temp[i] += b[i] * step;
            }
            t += step;
        }
        let names = ["+x", "-x", "+y", "-y", "+z", "-z", "interior"];
        for (n, name) in names.iter().enumerate() {
            let at =
                world.read_at(place(&format!("bus.{name}.temperature")), t);
            assert!(
                (at - temp[n]).abs() < 1e-3,
                "bus.{name} {at}, stepped {}",
                temp[n]
            );
        }
    }

    /// What a load, a battery and a solar array put on the masses they
    /// are `at` follows the battery's voltage, which climbs as it charges:
    /// the solver follows the ramp exactly, so a step by step integration
    /// agrees, read once or every second; and a face of solar cells with
    /// its array on it gives up the array's power, not its efficiency's
    /// share.
    #[test]
    fn heat_at_a_mass_follows_the_battery_exactly() {
        use tcsprotocol::node::physical::bodies::STEFAN_BOLTZMANN;
        use tcsprotocol::node::physical::coating::coating;
        tcsprotocol::node::physical::provisional::allow_on_this_thread();
        let text = "components:
  - type sun:
      - component: sun
        distance: \"1 AU\"
  - type battery:
      - component: battery
        capacity: \"1 Ah\"
        charge: \"0.5\"
        empty: \"24 V\"
        full: \"32 V\"
        resistance: \"0.1 ohm\"
        at: box
  - type bus:
      - component: bus
  - type load:
      - component: avionics
        current: \"2 A\"
        at: box
  - type solar_array:
      - component: array
        current: \"3 A\"
        at: panel
  - type thermal_mass:
      - component: box
        capacity: \"200 J/K\"
        start: \"290 K\"
      - component: panel
        capacity: \"300 J/K\"
        start: \"280 K\"
  - type thermal_link:
      - component: strap
        between: box, panel
        conductance: \"1 W/K\"
  - type surface:
      - component: cells
        at: panel
        sun: sun
        facing: sun
        area: \"0.5 m^2\"
        coating: solar_cells
        reference: \"300 K\"
connections:
  - from: sun.light
    to: array.light
  - from: array.current
    to: bus.supply
  - from: avionics.current
    to: bus.demand
  - from: bus.current
    to: battery.offered
  - from: battery.voltage
    to: avionics.supply
  - from: battery.voltage
    to: array.supply
";
        let cells = coating("solar_cells").expect("a coating");
        let (a, e) = (cells.absorptivity, cells.emissivity);
        let radiates = e * STEFAN_BOLTZMANN * 0.5;
        // A charging ampere: 24 V empty, 8 V more full, half full at the
        // start, and a tenth of a volt over its resistance.
        let volts = |t: f64| 24.0 + 8.0 * (0.5 + t / 3600.0) + 0.1;
        let rate = |t: f64, [b, p]: [f64; 2]| {
            let v = volts(t);
            let box_heat = 2.0 * v + 0.1 + (p - b);
            let panel_heat = a * 0.5 * 1361.0 - 3.0 * v
                + 3.0 * radiates * 300f64.powi(4)
                - 4.0 * radiates * 300f64.powi(3) * p
                + (b - p);
            [box_heat / 200.0, panel_heat / 300.0]
        };
        let mut temps = [290.0, 280.0];
        let (step, end) = (0.01, 1000.0);
        let mut t = 0.0;
        while t < end - step / 2.0 {
            let k = rate(t, temps);
            let mid =
                [temps[0] + k[0] * step / 2.0, temps[1] + k[1] * step / 2.0];
            let k = rate(t + step / 2.0, mid);
            temps = [temps[0] + k[0] * step, temps[1] + k[1] * step];
            t += step;
        }
        for every in [None, Some(1.0)] {
            let (world, place) = world_of(text);
            if let Some(every) = every {
                let mut at = 0.0;
                while at < end {
                    world.read_at(place("box.temperature"), at);
                    at += every;
                }
            }
            for (n, name) in ["box", "panel"].iter().enumerate() {
                let got =
                    world.read_at(place(&format!("{name}.temperature")), end);
                assert!(
                    (got - temps[n]).abs() < 1e-3,
                    "{name}, read every {every:?}: {got}, stepped {}",
                    temps[n]
                );
            }
        }
    }

    /// A resistive load and a regulated one on a battery of a whole ohm:
    /// each second the battery and the loads come to agree, and the
    /// currents are held to the next, so the voltage is what a step by step
    /// working of the same says, read once or every tenth of a second.
    #[test]
    fn loads_follow_their_supply_a_step_at_a_time() {
        tcsprotocol::node::physical::provisional::allow_on_this_thread();
        let text = "components:
  - type battery:
      - component: battery
        capacity: \"2 Ah\"
        charge: \"0.5\"
        empty: \"24 V\"
        full: \"32 V\"
        resistance: \"1 ohm\"
  - type bus:
      - component: bus
  - type load:
      - component: lamp
        current: \"2 A\"
        voltage: \"28 V\"
        law: resistive
      - component: radio
        current: \"3 A\"
        voltage: \"28 V\"
        law: regulated
connections:
  - from: lamp.current
    to: bus.demand
  - from: radio.current
    to: bus.demand
  - from: bus.current
    to: battery.offered
  - from: battery.voltage
    to: lamp.supply
  - from: battery.voltage
    to: radio.supply
";
        let open = |coulombs: f64| 24.0 + 8.0 * coulombs / 7200.0;
        let drawn = |v: f64| 2.0 * v / 28.0 + 84.0 / v;
        let mut coulombs = 3600.0;
        let mut current = 0.0;
        for _ in 0..=600 {
            let mut v = open(coulombs);
            for _ in 0..200 {
                v = open(coulombs) - drawn(v);
            }
            current = drawn(v);
            coulombs -= current;
        }
        // Half a second into the step at 600 s, not the whole of it.
        coulombs += current / 2.0;
        let want = open(coulombs) - current;
        for every in [None, Some(0.1)] {
            let (world, place) = world_of(text);
            if let Some(every) = every {
                let mut at = 0.0;
                while at < 600.5 {
                    world.read_at(place("battery.voltage"), at);
                    at += every;
                }
            }
            let got = world.read_at(place("battery.voltage"), 600.5);
            assert!(
                (got - want).abs() < 1e-6,
                "read every {every:?}: {got} V, worked {want} V"
            );
        }
    }
}
