//! A rectangular wave: a function generator's pulse output, as a
//! computation that takes nothing and sends a whole number moving between
//! two states on a schedule of its own.
//!
//! Its settings are a function generator's, in the words IEEE Std 181
//! gives them -- high and low state, period, pulse duration or duty factor,
//! rise and fall time, phase -- so that an engineer reads a node the way
//! they read the instrument. See `docs/tcspecial-design.rst`, "Compute
//! elements".
//!
//! Both the rules and the arithmetic are here: what a wave sends at an
//! instant is a fact about its settings that the vehicle computes and that
//! a ground tool may want to draw, and one statement of it is one place for
//! it to be right. tcspecial's port only asks it.

use std::collections::BTreeMap;
use tcsos::time::Duration;

use crate::link_type::{Basic, LinkType};
use crate::Scalar;

use super::stated_type;

/// The function's name, as a configuration writes it.
pub const FUNCTION: &str = "rectangular_wave";

/// What a rectangular wave is told, by name: the list `params_of` holds a
/// node to.
pub const ATTRIBUTES: &[&str] = &[
    "function",
    "type-out",
    "high_state",
    "low_state",
    "period",
    "pulse_duration",
    "duty_factor",
    "rise_time",
    "fall_time",
    "phase",
    "polling_interval",
];

/// The longest period, in nanoseconds: 2^61, about 73 years. The
/// arithmetic multiplies a time within the period, doubled, by the
/// difference between the states, which is at most 2^64, and the product
/// must fit in 128 bits.
const MOST_PERIOD_NS: u128 = 1 << 61;

/// A rectangular wave's settings, read and checked.
///
/// Every time is in nanoseconds, the clock's own step, so that the
/// arithmetic is whole numbers and a `u64` wave loses nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectangularWaveParams {
    /// What it sends: `boolean`, `u8`, `u16`, `u32` or `u64`.
    pub sends: Basic,
    /// The high state.
    pub high: u64,
    /// The low state, no more than the high.
    pub low: u64,
    /// One full cycle, in nanoseconds: above nought.
    pub period: u128,
    /// The time high, between the halfway crossings of the two edges, in
    /// nanoseconds.
    pub pulse: u128,
    /// The rising edge's length, in nanoseconds.
    pub rise: u128,
    /// The falling edge's length, in nanoseconds.
    pub fall: u128,
    /// Where in the cycle the wave starts, in nanoseconds from the halfway
    /// crossing of the rising edge: less than the period.
    pub phase: u128,
}

/// Reads a rectangular wave's settings, or says what is wrong with them.
///
/// The attributes have already been held to [`ATTRIBUTES`] by the caller.
///
/// # Arguments
///
/// * `attributes` - The node's attributes.
///
/// # Returns
///
/// The settings.
///
/// # Errors
///
/// A message, naming the attribute, for a type it cannot send, a state the
/// type does not hold or a high state below the low, a pulse duration and a
/// duty factor stated together or neither, a time or a percentage or an
/// angle out of its range, edges that do not fit the time high or the time
/// low, or edges on a `boolean` wave.
pub fn params_of(
    attributes: &BTreeMap<String, Scalar>,
) -> Result<RectangularWaveParams, String> {
    let sends = match stated_type(attributes, "type-out")? {
        LinkType::Basic(
            basic @ (Basic::Boolean
            | Basic::U8
            | Basic::U16
            | Basic::U32
            | Basic::U64),
        ) => basic,
        other => {
            return Err(format!(
                "type-out is {other}, and a rectangular wave sends a \
                 boolean, u8, u16, u32 or u64"
            ))
        }
    };

    let high = state(attributes, "high_state", sends)?;
    let low = state(attributes, "low_state", sends)?;
    if high < low {
        return Err(format!(
            "high_state is {high} and low_state is {low}: the high state \
             is the higher of the two, so they are the wrong way round"
        ));
    }

    let period = time(attributes, "period")?.ok_or_else(|| {
        "period is not set: a rectangular wave states how long one full \
         cycle takes, such as 2 s"
            .to_string()
    })?;
    if period > MOST_PERIOD_NS {
        return Err("period is longer than a rectangular wave can count, \
                    about 73 years"
            .to_string());
    }

    let pulse = match (
        time(attributes, "pulse_duration")?,
        attributes.get("duty_factor"),
    ) {
        (Some(_), Some(_)) => {
            return Err("pulse_duration and duty_factor are both set: each \
                        fixes the other for a given period, so state one \
                        and remove the other"
                .to_string())
        }
        (None, None) => {
            return Err("neither pulse_duration nor duty_factor is set: state \
                        one, the time high (pulse_duration: 500 ms) or its \
                        share of the period (duty_factor: 25 %)"
                .to_string())
        }
        (Some(pulse), None) => {
            if pulse == 0 || pulse > period {
                return Err(format!(
                    "pulse_duration is {}, and it must be above nought and \
                     at most the period, {}",
                    shown(pulse),
                    shown(period)
                ));
            }
            pulse
        }
        (None, Some(said)) => {
            let duty = percent(said.as_str())?;
            // As a whole number of nanoseconds, rounded: the clock's step is
            // as fine as anything can be timed here.
            let pulse = (period as f64 * duty / 100.0).round() as u128;
            // A share too small for the period rounds to no pulse at all, a
            // wave that is always low.
            if pulse == 0 {
                return Err(format!(
                    "duty_factor is {}, and of a period of {} that is less \
                     than the clock's step of 1 ns: give a larger duty \
                     factor or a longer period",
                    said.as_str().trim(),
                    shown(period)
                ));
            }
            pulse
        }
    };

    let rise = edge(attributes, "rise_time")?;
    let fall = edge(attributes, "fall_time")?;
    if sends == Basic::Boolean && (rise != 0 || fall != 0) {
        return Err("rise_time and fall_time must be nought on a boolean \
                    wave: a boolean has no level between true and false for \
                    an edge to pass through"
            .to_string());
    }
    // Half of each edge lies inside the pulse duration, measured between
    // the halfway crossings, and half outside it: both halves must fit in
    // the time high, and both in the time low. Compared doubled, so that
    // halves stay whole numbers.
    let edges = rise + fall;
    if 2 * pulse < edges {
        return Err(format!(
            "the edges do not fit in the time high: half the rise_time and \
             half the fall_time ({}) are more than the pulse duration ({})",
            shown(edges.div_ceil(2)),
            shown(pulse)
        ));
    }
    if 2 * (period - pulse) < edges {
        return Err(format!(
            "the edges do not fit in the time low: half the rise_time and \
             half the fall_time ({}) are more than the period less the pulse \
             duration ({})",
            shown(edges.div_ceil(2)),
            shown(period - pulse)
        ));
    }

    let phase = match attributes.get("phase") {
        None => 0,
        Some(said) => {
            let degrees = angle(said.as_str())?;
            // Rounded to the clock's step, and kept within the cycle: a
            // phase that rounds up to the whole period is the start of it.
            (period as f64 * degrees / 360.0).round() as u128 % period
        }
    };

    Ok(RectangularWaveParams {
        sends,
        high,
        low,
        period,
        pulse,
        rise,
        fall,
        phase,
    })
}

impl RectangularWaveParams {
    /// Gives the value the wave has at an instant.
    ///
    /// A cycle starts where the rising edge crosses halfway between the
    /// states, IEEE Std 181's reference instant, from which the pulse
    /// duration is measured too. The rising edge begins half the rise time
    /// before it. The value rises along
    /// a straight line from the low state to the high over the rise time,
    /// stays high, falls along a straight line over the fall time, and stays
    /// low until the period ends. On an edge it is the whole number nearest
    /// the line, worked out in whole numbers.
    ///
    /// # Arguments
    ///
    /// * `since` - How long since the wave started, on a monotonic clock.
    ///
    /// # Returns
    ///
    /// The value, between the low state and the high.
    pub fn value_at(&self, since: Duration) -> u64 {
        // Equal states are a wave that never moves: no edge, however its
        // times are set.
        if self.high == self.low {
            return self.high;
        }
        let at = since.as_nanos() % self.period + self.phase;
        // Doubled, so that the halves of the edges are whole numbers: the
        // high plateau is the pulse duration less half of each edge, and
        // the cycle, counted from the halfway crossing, is moved on half
        // the rise time to be counted from where the rising edge begins.
        let at2 = (2 * at + self.rise) % (2 * self.period);
        let rise2 = 2 * self.rise;
        let fall2 = 2 * self.fall;
        let plateau2 = 2 * self.pulse - self.rise - self.fall;
        let span = u128::from(self.high - self.low);
        // The whole number nearest span * part / whole, part <= whole.
        let along = |part: u128, whole: u128| -> u64 {
            let near = (2 * span * part + whole) / (2 * whole);
            // At most span, which came from a u64.
            u64::try_from(near).unwrap_or(u64::MAX)
        };
        if at2 < rise2 {
            self.low + along(at2, rise2)
        } else if at2 < rise2 + plateau2 {
            self.high
        } else if at2 < rise2 + plateau2 + fall2 {
            self.high - along(at2 - rise2 - plateau2, fall2)
        } else {
            self.low
        }
    }

    /// Writes a value as the wave sends it: most significant byte first,
    /// at its type's width, and a `boolean` as the one byte 1 or 0.
    ///
    /// # Arguments
    ///
    /// * `value` - A value [`Self::value_at`] gave.
    /// * `out`   - Where it is written, from the start: at least eight
    ///             bytes.
    ///
    /// # Returns
    ///
    /// How many bytes of `out` were written.
    pub fn write(&self, value: u64, out: &mut [u8]) -> usize {
        let width = self.sends.width().unwrap_or(1);
        out[..width].copy_from_slice(&value.to_be_bytes()[8 - width..]);
        width
    }

    /// Gives the pulse duration's share of the period, as a percentage:
    /// what tcs-cfge shows for a node that states its pulse duration.
    ///
    /// # Returns
    ///
    /// The duty factor, a percentage above 0 and at most 100.
    pub fn duty_factor(&self) -> f64 {
        self.pulse as f64 * 100.0 / self.period as f64
    }

    /// Gives one cycle's shape, for drawing it: the corners of the line
    /// [`Self::value_at`] follows, from the cycle's start, where the rising
    /// edge crosses halfway, to the same place a period later.
    ///
    /// Each corner is a share of the period along, 0 to 1, and a level
    /// between the low state, 0, and the high state, 1. The rising edge's
    /// second half comes first and its first half last, the cycle starting
    /// halfway up it. A wave whose states are equal never moves and is drawn
    /// level at a half; one high for the whole period is drawn level at 1.
    ///
    /// # Returns
    ///
    /// The corners, in order, six of them.
    pub fn outline(&self) -> [(f64, f64); 6] {
        // Level lines, with their six corners spread along them.
        let level = |at: f64| {
            [
                (0.0, at),
                (0.2, at),
                (0.4, at),
                (0.6, at),
                (0.8, at),
                (1.0, at),
            ]
        };
        if self.high == self.low {
            return level(0.5);
        }
        if self.pulse == self.period {
            return level(1.0);
        }
        let share = |ns: u128| ns as f64 / self.period as f64;
        let (rise, fall, pulse) =
            (share(self.rise), share(self.fall), share(self.pulse));
        [
            (0.0, 0.5),
            (rise / 2.0, 1.0),
            (pulse - fall / 2.0, 1.0),
            (pulse + fall / 2.0, 0.0),
            (1.0 - rise / 2.0, 0.0),
            (1.0, 0.5),
        ]
    }

    /// Gives where in the cycle the wave is when the node opens: its phase,
    /// as a share of the period from the cycle's start.
    ///
    /// # Returns
    ///
    /// The share, at least 0 and less than 1.
    pub fn start_share(&self) -> f64 {
        self.phase as f64 / self.period as f64
    }

    /// Writes the duty factor as a node would state it, such as `25 %`, to
    /// at most three places, with no trailing nought: what tcs-cfge shows
    /// for a node that states its pulse duration.
    ///
    /// # Returns
    ///
    /// The duty factor, as text.
    pub fn duty_factor_text(&self) -> String {
        let said = format!("{:.3}", self.duty_factor());
        let said = said.trim_end_matches('0').trim_end_matches('.');
        format!("{said} %")
    }

    /// Writes the pulse duration as a node would state it, in the largest
    /// of s, ms, us and ns it is a whole number of, such as `500 ms`: what
    /// tcs-cfge shows for a node that states its duty factor.
    ///
    /// # Returns
    ///
    /// The pulse duration, as text.
    pub fn pulse_duration_text(&self) -> String {
        let units: [(u128, &str); 3] =
            [(1_000_000_000, "s"), (1_000_000, "ms"), (1_000, "us")];
        for (size, unit) in units {
            if self.pulse.is_multiple_of(size) {
                return format!("{} {unit}", self.pulse / size);
            }
        }
        format!("{} ns", self.pulse)
    }
}

/// Reads one of the two states.
///
/// # Arguments
///
/// * `attributes` - The node's attributes.
/// * `name`       - `high_state` or `low_state`.
/// * `sends`      - The wave's type, which the state must fit.
///
/// # Returns
///
/// The state.
///
/// # Errors
///
/// A message when it is not set, not a whole number, or too large for the
/// type.
fn state(
    attributes: &BTreeMap<String, Scalar>,
    name: &str,
    sends: Basic,
) -> Result<u64, String> {
    let said = attributes.get(name).ok_or_else(|| {
        format!(
            "{name} is not set: a rectangular wave states both of its states"
        )
    })?;
    let text = said.as_str().trim();
    let value: u64 = text.parse().map_err(|_| {
        format!(
            "{name}: \"{text}\" is not a whole number of nought or more, \
             which a {} holds",
            sends.name()
        )
    })?;
    let most: u64 = match sends {
        Basic::Boolean => 1,
        other => match other.bits() {
            Some(64) | None => u64::MAX,
            Some(bits) => (1 << bits) - 1,
        },
    };
    if value > most {
        return Err(format!(
            "{name} is {value}, and a {} holds at most {most}",
            sends.name()
        ));
    }
    Ok(value)
}

/// Reads a length of time, where it is stated.
///
/// # Arguments
///
/// * `attributes` - The node's attributes.
/// * `name`       - The attribute.
///
/// # Returns
///
/// Nanoseconds, or `None` where it is not stated.
///
/// # Errors
///
/// A message naming the attribute when it is not a length of time.
fn time(
    attributes: &BTreeMap<String, Scalar>,
    name: &str,
) -> Result<Option<u128>, String> {
    attributes
        .get(name)
        .map(|said| {
            crate::graph::parse_interval(said.as_str().trim())
                .map(|interval| interval.as_nanos())
                .map_err(|why| format!("{name}: {why}"))
        })
        .transpose()
}

/// Reads an edge's length, which may be nought, a square edge, as it is
/// where a node states none: the one length of time here that may.
///
/// # Arguments
///
/// * `attributes` - The node's attributes.
/// * `name`       - `rise_time` or `fall_time`.
///
/// # Returns
///
/// Nanoseconds.
///
/// # Errors
///
/// A message naming the attribute when it is not a length of time.
fn edge(
    attributes: &BTreeMap<String, Scalar>,
    name: &str,
) -> Result<u128, String> {
    let Some(said) = attributes.get(name) else {
        return Ok(0);
    };
    // A number of nought in a unit of time: the interval reader refuses a
    // length of nothing, which everywhere else is a mistake. The unit is
    // held to what the reader takes, by reading one of it, so that `0 m`
    // and `0 bananas` are refused as any other length in them would be,
    // with the reader's own word on what to write.
    let text = said.as_str();
    let number = text.trim_end_matches(|c: char| c.is_alphabetic()).trim();
    let unit = &text[number.len()..];
    if number.parse::<f64>().is_ok_and(|n| n == 0.0)
        && !unit.is_empty()
        && crate::graph::parse_interval(&format!("1{unit}")).is_ok()
    {
        return Ok(0);
    }
    Ok(time(attributes, name)?.unwrap_or(0))
}

/// Reads a duty factor: a percentage written with its sign, `25 %`.
///
/// The sign is required, as a time's unit is: IEEE Std 181 gives a duty
/// factor as a ratio and an instrument as a percentage, so a bare 0.25
/// could be read either way.
///
/// # Arguments
///
/// * `said` - What the file says.
///
/// # Returns
///
/// The percentage, above 0 and at most 100.
///
/// # Errors
///
/// A message when it has no sign, is not a number, or is out of range.
fn percent(said: &str) -> Result<f64, String> {
    let text = said.trim();
    let number = text.strip_suffix('%').ok_or_else(|| {
        format!(
            "duty_factor: \"{text}\" has no percent sign: write it as a \
             percentage, such as 25 %"
        )
    })?;
    let duty: f64 = number.trim().parse().map_err(|_| {
        format!("duty_factor: \"{text}\" is not a percentage, such as 25 %")
    })?;
    if !(duty > 0.0 && duty <= 100.0) {
        return Err(format!(
            "duty_factor is {text}, and it must be above 0 % and at most \
             100 %"
        ));
    }
    Ok(duty)
}

/// Reads a phase: an angle in degrees, written with its unit, `90 deg` or
/// `90°`.
///
/// # Arguments
///
/// * `said` - What the file says.
///
/// # Returns
///
/// The angle, at least 0 and less than 360.
///
/// # Errors
///
/// A message when it has no unit, is not a number, or is out of range.
fn angle(said: &str) -> Result<f64, String> {
    let text = said.trim();
    let number = text
        .strip_suffix("deg")
        .or_else(|| text.strip_suffix('°'))
        .ok_or_else(|| {
            format!(
                "phase: \"{text}\" has no unit: write it in degrees, such as \
                 90 deg"
            )
        })?;
    let degrees: f64 = number.trim().parse().map_err(|_| {
        format!("phase: \"{text}\" is not an angle, such as 90 deg")
    })?;
    if !(0.0..360.0).contains(&degrees) {
        return Err(format!(
            "phase is {text}, and it must be at least 0 deg and less than \
             360 deg, a whole cycle being the same place as none"
        ));
    }
    Ok(degrees)
}

/// Shows a length of time for a message, in the largest unit that keeps it
/// a whole number where it can.
///
/// # Arguments
///
/// * `ns` - Nanoseconds.
///
/// # Returns
///
/// The time, such as `500 ms`.
fn shown(ns: u128) -> String {
    for (step, unit) in [(1_000_000_000, "s"), (1_000_000, "ms"), (1_000, "us")]
    {
        if ns >= step && ns.is_multiple_of(step) {
            return format!("{} {unit}", ns / step);
        }
    }
    if ns >= 1_000 {
        format!("{} us", ns as f64 / 1_000.0)
    } else {
        format!("{ns} ns")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a wave's attributes from pairs.
    ///
    /// # Arguments
    ///
    /// * `pairs` - Each attribute and what it says.
    ///
    /// # Returns
    ///
    /// The attributes.
    fn said(pairs: &[(&str, &str)]) -> BTreeMap<String, Scalar> {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), Scalar::of(*value)))
            .collect()
    }

    /// A u16 wave: 4000 high, 100 low, 2 s, a quarter of it high.
    const BASE: &[(&str, &str)] = &[
        ("type-out", "u16"),
        ("high_state", "4000"),
        ("low_state", "100"),
        ("period", "2 s"),
        ("duty_factor", "25 %"),
    ];

    /// Builds the base wave with some attributes added or replaced.
    ///
    /// # Arguments
    ///
    /// * `more` - The attributes to add or replace.
    ///
    /// # Returns
    ///
    /// The settings, or why they were refused.
    fn wave(more: &[(&str, &str)]) -> Result<RectangularWaveParams, String> {
        let mut all = said(BASE);
        all.extend(said(more));
        params_of(&all)
    }

    /// Milliseconds as a duration.
    ///
    /// # Arguments
    ///
    /// * `ms` - Milliseconds.
    ///
    /// # Returns
    ///
    /// The duration.
    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn a_square_edged_wave_is_high_then_low() {
        let w = wave(&[]).unwrap();
        assert_eq!(w.value_at(ms(0)), 4000);
        assert_eq!(w.value_at(ms(499)), 4000);
        assert_eq!(w.value_at(ms(500)), 100);
        assert_eq!(w.value_at(ms(1999)), 100);
        assert_eq!(w.value_at(ms(2000)), 4000, "the next cycle");
    }

    #[test]
    fn the_pulse_duration_is_measured_at_the_halfway_crossings() {
        let w =
            wave(&[("rise_time", "100 ms"), ("fall_time", "200 ms")]).unwrap();
        // The cycle starts halfway up, the edge having begun 50 ms before,
        // and is halfway down 500 ms later.
        assert_eq!(w.value_at(ms(0)), 2050);
        assert_eq!(w.value_at(ms(50)), 4000);
        // The plateau is 500 - 50 - 100 = 350 ms, ending at 400 ms; the
        // fall's halfway point is 100 ms later.
        assert_eq!(w.value_at(ms(399)), 4000);
        assert_eq!(w.value_at(ms(500)), 2050);
        assert_eq!(w.value_at(ms(600)), 100);
        assert_eq!(w.value_at(ms(1950)), 100, "where the next edge begins");
        assert_eq!(w.value_at(ms(1975)), 1075);
    }

    #[test]
    fn an_edge_gives_the_nearest_whole_number() {
        let w = wave(&[
            ("high_state", "3"),
            ("low_state", "0"),
            ("rise_time", "100 ms"),
        ])
        .unwrap();
        // 10, 20 and 50 ms into the edge, which begins 50 ms before the
        // cycle: 3 * 10/100 = 0.3, 3 * 20/100 = 0.6, 3 * 50/100 = 1.5.
        assert_eq!(w.value_at(ms(1960)), 0);
        assert_eq!(w.value_at(ms(1970)), 1);
        assert_eq!(w.value_at(ms(0)), 2, "a half rounds up");
    }

    #[test]
    fn a_u64_wave_loses_nothing() {
        let w = wave(&[
            ("type-out", "u64"),
            ("high_state", "18446744073709551615"),
            ("low_state", "0"),
            ("rise_time", "100 ms"),
        ])
        .unwrap();
        assert_eq!(w.value_at(ms(50)), u64::MAX);
        assert_eq!(w.value_at(ms(0)), 1 << 63, "halfway, rounded up");
        let mut out = [0u8; 8];
        assert_eq!(w.write(u64::MAX, &mut out), 8);
        assert_eq!(out, [0xff; 8]);
    }

    #[test]
    fn the_unstated_one_is_written_as_a_node_would_state_it() {
        let w = wave(&[]).unwrap();
        assert_eq!(w.pulse_duration_text(), "500 ms");
        assert_eq!(w.duty_factor_text(), "25 %");
        let w = wave(&[("duty_factor", "12.5 %")]).unwrap();
        assert_eq!(w.pulse_duration_text(), "250 ms");
        assert_eq!(w.duty_factor_text(), "12.5 %");
        let w = wave(&[("period", "3 s"), ("duty_factor", "50 %")]).unwrap();
        assert_eq!(w.pulse_duration_text(), "1500 ms");
        let w = wave(&[("period", "3 s"), ("duty_factor", "100 %")]).unwrap();
        assert_eq!(w.pulse_duration_text(), "3 s");
        // And a node stating its pulse duration, whose duty factor is shown.
        let mut stated = said(BASE);
        stated.remove("duty_factor");
        stated.insert("pulse_duration".into(), Scalar::of("150 ms"));
        let w = params_of(&stated).unwrap();
        assert_eq!(w.duty_factor_text(), "7.5 %");
        stated.insert("pulse_duration".into(), Scalar::of("1 ms"));
        stated.insert("period".into(), Scalar::of("3 ms"));
        assert_eq!(params_of(&stated).unwrap().duty_factor_text(), "33.333 %");
    }

    #[test]
    fn its_outline_is_the_line_it_follows() {
        // 100 ms up, 200 ms down, 500 ms between the halfway crossings, of
        // 2 s: halfway up at the start, high at 50 ms, starting down at
        // 400 ms, low at 600 ms, starting up at 1950 ms.
        let w =
            wave(&[("rise_time", "100 ms"), ("fall_time", "200 ms")]).unwrap();
        let corners = w.outline();
        let expected = [
            (0.0, 0.5),
            (0.025, 1.0),
            (0.2, 1.0),
            (0.3, 0.0),
            (0.975, 0.0),
            (1.0, 0.5),
        ];
        for (got, want) in corners.iter().zip(expected) {
            assert!(
                (got.0 - want.0).abs() < 1e-9 && got.1 == want.1,
                "{corners:?}"
            );
        }
        // And the line agrees with the values sent, at each corner.
        for (share, level) in corners {
            let at = ms((share * 2000.0).round() as u64);
            let value = w.value_at(at) as f64;
            assert!(
                (value - (100.0 + level * 3900.0)).abs() <= 1.0,
                "{share}: {value}"
            );
        }
        assert_eq!(wave(&[("phase", "90 deg")]).unwrap().start_share(), 0.25);
        assert!(wave(&[("duty_factor", "100 %")])
            .unwrap()
            .outline()
            .iter()
            .all(|corner| corner.1 == 1.0));
    }

    #[test]
    fn the_phase_shifts_where_it_starts() {
        // 90 deg of 2 s is 500 ms in: the start of the low state.
        let w = wave(&[("phase", "90 deg")]).unwrap();
        assert_eq!(w.value_at(ms(0)), 100);
        assert_eq!(w.value_at(ms(1499)), 100);
        assert_eq!(w.value_at(ms(1500)), 4000);
        let w = wave(&[("phase", "45°")]).unwrap();
        assert_eq!(w.value_at(ms(0)), 4000);
        assert_eq!(w.value_at(ms(250)), 100);
    }

    #[test]
    fn a_square_edge_may_be_written_as_nought() {
        assert_eq!(
            wave(&[("rise_time", "0 s"), ("fall_time", "0 ms")]).unwrap(),
            wave(&[]).unwrap()
        );
    }

    /// A nought is read only in a unit of time the reader knows, as any
    /// other length is: a nought in no unit, a made-up one or an ambiguous
    /// one is refused.
    #[test]
    fn a_nought_edge_in_no_known_unit_is_refused() {
        for said in ["0 bananas", "0 m", "0ms", "0", "0 µs"] {
            let refused = wave(&[("rise_time", said)]);
            assert!(refused.is_err(), "{said:?} was taken: {refused:?}");
        }
        let hint = wave(&[("rise_time", "0 m")]).unwrap_err();
        assert!(hint.contains("min"), "{hint}");
    }

    /// A duty factor too small for its period, which would round to no
    /// pulse at all, is refused, as a pulse_duration of nought is.
    #[test]
    fn a_duty_factor_that_rounds_to_no_pulse_is_refused() {
        let refused =
            wave(&[("period", "1 us"), ("duty_factor", "0.01 %")]).unwrap_err();
        assert!(refused.contains("duty_factor"), "{refused}");
        assert!(wave(&[("period", "1 us"), ("duty_factor", "99.99 %")]).is_ok());
    }

    #[test]
    fn equal_states_never_move() {
        let w = wave(&[
            ("high_state", "7"),
            ("low_state", "7"),
            ("rise_time", "100 ms"),
            ("fall_time", "100 ms"),
        ])
        .unwrap();
        for t in (0..2000).step_by(10) {
            assert_eq!(w.value_at(ms(t)), 7, "at {t} ms");
        }
    }

    #[test]
    fn a_duty_factor_of_100_is_always_high() {
        let w = wave(&[("duty_factor", "100 %")]).unwrap();
        for t in (0..4000).step_by(100) {
            assert_eq!(w.value_at(ms(t)), 4000, "at {t} ms");
        }
    }

    #[test]
    fn a_pulse_duration_is_the_time_high() {
        let mut all = said(BASE);
        all.remove("duty_factor");
        all.extend(said(&[("pulse_duration", "500 ms")]));
        let w = params_of(&all).unwrap();
        assert_eq!(w, wave(&[]).unwrap());
        assert_eq!(w.duty_factor(), 25.0);
    }

    #[test]
    fn a_boolean_wave_is_one_byte_of_1_or_0() {
        let w = wave(&[
            ("type-out", "boolean"),
            ("high_state", "1"),
            ("low_state", "0"),
        ])
        .unwrap();
        let mut out = [0u8; 8];
        assert_eq!(w.write(w.value_at(ms(0)), &mut out), 1);
        assert_eq!(out[0], 1);
        assert_eq!(w.write(w.value_at(ms(600)), &mut out), 1);
        assert_eq!(out[0], 0);
    }

    /// Says whether a wave is refused with a message holding some text.
    ///
    /// # Arguments
    ///
    /// * `more` - The attributes to add or replace.
    /// * `says` - Text the message must hold.
    fn refused(more: &[(&str, &str)], says: &str) {
        match wave(more) {
            Ok(w) => panic!("{more:?} was taken: {w:?}"),
            Err(why) => assert!(why.contains(says), "{more:?}: {why}"),
        }
    }

    #[test]
    fn what_it_cannot_send_is_refused() {
        refused(&[("type-out", "i16")], "sends a boolean, u8");
        refused(&[("type-out", "kelvin")], "sends a boolean, u8");
        refused(&[("high_state", "70000")], "holds at most 65535");
        refused(&[("high_state", "-1")], "not a whole number");
        refused(
            &[("type-out", "boolean"), ("high_state", "2")],
            "holds at most 1",
        );
    }

    #[test]
    fn a_high_state_below_the_low_is_refused() {
        refused(&[("high_state", "50")], "the wrong way round");
    }

    #[test]
    fn pulse_duration_and_duty_factor_are_one_or_the_other() {
        refused(&[("pulse_duration", "500 ms")], "both set");
        let mut none = said(BASE);
        none.remove("duty_factor");
        assert!(params_of(&none).unwrap_err().contains("neither"));
    }

    #[test]
    fn times_and_shares_out_of_range_are_refused() {
        refused(&[("period", "0 s")], "period:");
        refused(&[("duty_factor", "0 %")], "above 0 %");
        refused(&[("duty_factor", "101 %")], "at most 100 %");
        refused(&[("duty_factor", "25")], "no percent sign");
        refused(&[("phase", "360 deg")], "less than 360 deg");
        refused(&[("phase", "90")], "no unit");
    }

    #[test]
    fn edges_that_do_not_fit_are_refused() {
        // Time high 500 ms: half of 600 + 500 is 550 ms.
        refused(
            &[("rise_time", "600 ms"), ("fall_time", "500 ms")],
            "do not fit in the time high",
        );
        // With a duty factor of 95 %, the time low is 100 ms: half of a
        // 250 ms rise is more.
        refused(
            &[("duty_factor", "95 %"), ("rise_time", "250 ms")],
            "do not fit in the time low",
        );
        refused(
            &[
                ("type-out", "boolean"),
                ("high_state", "1"),
                ("low_state", "0"),
                ("rise_time", "1 ms"),
            ],
            "nought on a boolean wave",
        );
    }
}
