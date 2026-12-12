//! A component's terminals: the places it is joined to other components and to
//! the simulator's simulated devices.
//!
//! Each component type has a fixed list of them, stated in its module and
//! nowhere else. A terminal has a direction, an input or an output, and a
//! kind: a value in one unit, a decision, on or off, or one of the types a
//! link carries, which a control or display states (see [`super::typed`]). A connection joins an
//! output to an input of the same kind, so a heater's heat, in watts, can
//! warm a zone, and cannot be read as its temperature.
//!
//! A terminal is written in a file as the component's name and its own,
//! joined by a dot: `zone.temperature`, `heater_1.on`.

use crate::unit::Unit;

/// Which way a terminal faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// The component is told something here: what it is driven to, or what
    /// another component gives it.
    In,
    /// The component says something here: what it is, or what it gives.
    Out,
}

/// Which side of the graph a control's or a display's terminal is on, as a
/// configuration node's terminals are: the world side carries what is read
/// towards the ground, a sensor's reading, and the moc side what the
/// vehicle sends back to drive something. An output joins only an input of
/// its own side; a simulated sensor reads only a world-side output, and a
/// simulated actuator drives only a moc-side input. The terminals of the
/// other physical types are on neither, and join as their kinds allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// What is read towards the ground: `world-out`, and a position of a
    /// selector switch.
    World,
    /// What the vehicle sends back to drive something: `moc-in`, `moc-out`.
    Moc,
}

impl Side {
    /// Says what it is, as a sentence names it.
    ///
    /// # Returns
    ///
    /// `the world side` or `the moc side`.
    pub fn describe(self) -> &'static str {
        match self {
            Side::World => "the world side",
            Side::Moc => "the moc side",
        }
    }
}

/// What a terminal carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A number in a unit, which is what a sensor reports and a
    /// conversion node reads back.
    Value(Unit),
    /// On or off, which is what a thermostat node sends to drive a set of
    /// discrete lines.
    Decision,
    /// Records, which a simulated device sends a few at a time, each whole
    /// in its packet, round and round: a lander's sky. What it reads as a
    /// number is which generation of records it is sending.
    Records,
    /// One of the types a link carries, `boolean`, a whole number or a
    /// float: a control's or a display's, as its `value_type` states. See
    /// [`super::typed`].
    Typed(crate::link_type::Basic),
    /// The type a component of a control's or a display's type states,
    /// before a component has stated it: what [`super::terminals_of`] gives
    /// for the type, which a component's own terminals replace with
    /// [`Kind::Typed`].
    Stated,
}

impl Kind {
    /// Says what it is, as a sentence names it.
    ///
    /// # Returns
    ///
    /// Its unit's name, `kelvin`, `a decision`, `records`, or its type's,
    /// `u16`.
    pub fn describe(self) -> &'static str {
        match self {
            Kind::Value(unit) => unit.name(),
            Kind::Decision => "a decision",
            Kind::Records => "records",
            Kind::Typed(basic) => basic.name(),
            Kind::Stated => "the type its value_type states",
        }
    }

    /// Says whether a terminal of this kind may be joined to one of that:
    /// the same kind, or a type not yet stated beside any type, which is
    /// how an editor, knowing only two components' types, asks whether a
    /// line between them can mean anything.
    ///
    /// # Arguments
    ///
    /// * `that` - The other end's kind.
    ///
    /// # Returns
    ///
    /// Whether they agree.
    pub fn joins(self, that: Kind) -> bool {
        match (self, that) {
            (Kind::Stated, Kind::Typed(_) | Kind::Stated)
            | (Kind::Typed(_), Kind::Stated) => true,
            _ => self == that,
        }
    }
}

/// How a panel says what an output sent, where it says more than the
/// bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// As its kind says it: a decision by the terminal's name, `landed` or
    /// `not landed`; records as their bytes.
    ByKind,
    /// A decision in these words, on and then off, where its name alone
    /// does not read as a state: a body's `contact`.
    Words(&'static str, &'static str),
    /// A lander's ratings, each as its percentage, who flew it and when:
    /// see [`super::lander::ratings_said`].
    Ratings,
}

/// One terminal of a component type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Terminal {
    /// Its name, which a file writes after the component's and a dot: the
    /// type's own, or, for a selector switch's outputs, the file's, which
    /// names each position, kept for as long as the program runs (see
    /// [`intern`]).
    pub name: &'static str,
    pub direction: Direction,
    pub kind: Kind,
    /// For an input: whether it takes the sum of every output connected to
    /// it, as heat does -- two heaters on one zone warm it with both -- or
    /// one output at most.
    pub sums: bool,
    /// For an input: whether it must be connected or driven. A heater's
    /// `on` must, or the heater is one nothing can switch; a zone's `heat`
    /// need not, a zone nothing warms being a zone.
    pub required: bool,
    /// For an output: how a panel says what it sent.
    pub said: Said,
    /// Which side it is on, for a control's or a display's; `None` for
    /// every other type's.
    pub side: Option<Side>,
}

impl Terminal {
    /// An input of this kind, taking one output at most, connected or not.
    ///
    /// # Arguments
    ///
    /// * `name` - Its name.
    /// * `kind` - What it carries.
    ///
    /// # Returns
    ///
    /// The terminal.
    pub const fn input(name: &'static str, kind: Kind) -> Terminal {
        Terminal {
            name,
            direction: Direction::In,
            kind,
            sums: false,
            required: false,
            said: Said::ByKind,
            side: None,
        }
    }

    /// An output of this kind.
    ///
    /// # Arguments
    ///
    /// * `name` - Its name.
    /// * `kind` - What it carries.
    ///
    /// # Returns
    ///
    /// The terminal.
    pub const fn output(name: &'static str, kind: Kind) -> Terminal {
        Terminal {
            name,
            direction: Direction::Out,
            kind,
            sums: false,
            required: false,
            said: Said::ByKind,
            side: None,
        }
    }

    /// This input, taking the sum of every output connected to it.
    ///
    /// # Returns
    ///
    /// The terminal, summing.
    pub const fn summing(self) -> Terminal {
        Terminal { sums: true, ..self }
    }

    /// This decision output, said in these words rather than by its name.
    ///
    /// # Arguments
    ///
    /// * `on`  - What a panel says while it is on.
    /// * `off` - And while it is off.
    ///
    /// # Returns
    ///
    /// The terminal.
    pub const fn said_as(
        self,
        on: &'static str,
        off: &'static str,
    ) -> Terminal {
        Terminal {
            said: Said::Words(on, off),
            ..self
        }
    }

    /// This records output, its records a lander's ratings.
    ///
    /// # Returns
    ///
    /// The terminal.
    pub const fn said_as_ratings(self) -> Terminal {
        Terminal {
            said: Said::Ratings,
            ..self
        }
    }

    /// What a panel says this output sent, in words, where its kind and
    /// [`Said`] have words for it: a decision as its state, `landed` or
    /// `not landed`, and a lander's ratings as they read.
    ///
    /// The one place this is decided, so that the simulator and the ground
    /// say the same thing of the same bytes.
    ///
    /// # Arguments
    ///
    /// * `data` - What it sent: a decision as the text `1` or `0`.
    ///
    /// # Returns
    ///
    /// The words, or `None` where there are none, or the bytes are not
    /// what the output sends: bytes that are wrong are what says they are.
    pub fn said(&self, data: &[u8]) -> Option<String> {
        let mut said = String::new();
        self.write_said(data, &mut said).then_some(said)
    }

    /// Writes what [`Terminal::said`] says, into text a caller keeps, so
    /// that a receiving loop allocates nothing once its text has room.
    ///
    /// # Arguments
    ///
    /// * `data` - What it sent.
    /// * `out`  - Where the words are written, after what is there.
    ///
    /// # Returns
    ///
    /// Whether there were words, and they were written.
    pub fn write_said(
        &self,
        data: &[u8],
        out: &mut impl std::fmt::Write,
    ) -> bool {
        match (self.kind, self.said) {
            (Kind::Decision, said) => {
                let on = match data {
                    b"1" => true,
                    b"0" => false,
                    _ => return false,
                };
                let written = match (said, on) {
                    (Said::Words(on, _), true) => out.write_str(on),
                    (Said::Words(_, off), false) => out.write_str(off),
                    (_, true) => out.write_str(self.name),
                    (_, false) => write!(out, "not {}", self.name),
                };
                written.is_ok()
            }
            (Kind::Records, Said::Ratings) => {
                super::lander::write_ratings_said(data, out)
            }
            _ => false,
        }
    }

    /// This terminal, on a side of the graph.
    ///
    /// # Arguments
    ///
    /// * `side` - Which.
    ///
    /// # Returns
    ///
    /// The terminal.
    pub const fn on(self, side: Side) -> Terminal {
        Terminal {
            side: Some(side),
            ..self
        }
    }

    /// This input, which must be connected or driven.
    ///
    /// # Returns
    ///
    /// The terminal, required.
    pub const fn must_be_joined(self) -> Terminal {
        Terminal {
            required: true,
            ..self
        }
    }
}

/// A terminal as a file names it: a component and one of its terminals.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct At {
    pub component: String,
    pub terminal: String,
}

impl At {
    /// Reads a terminal as a file writes it.
    ///
    /// # Arguments
    ///
    /// * `what` - The setting it is written in, for the complaint.
    /// * `said` - The terminal: `zone.temperature`.
    ///
    /// # Returns
    ///
    /// The component's name and the terminal's.
    ///
    /// # Errors
    ///
    /// A message for one that is not two names joined by one dot.
    pub fn parse(what: &str, said: &str) -> Result<At, String> {
        let said = said.trim();
        // At the last dot: a structure's masses are named with one of their
        // own, `bus.+x`, and the terminal's name never has one.
        match said.rsplit_once('.') {
            Some((component, terminal))
                if !component.trim().is_empty()
                    && !terminal.trim().is_empty() =>
            {
                Ok(At {
                    component: component.trim().to_string(),
                    terminal: terminal.trim().to_string(),
                })
            }
            _ => Err(format!(
                "{what}: \"{said}\" is not a terminal: write the component's \
                 name and the terminal's, joined by a dot, such as \
                 zone.temperature"
            )),
        }
    }
}

impl std::fmt::Display for At {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.component, self.terminal)
    }
}

/// Makes a control's or display's `terminals`: its terminals for each type
/// of [`typed::VALUE_TYPES`](super::typed::VALUE_TYPES), made once each as
/// constants, so that a component's are as fixed as any other type's, and
/// the function that gives a component the ones of the type it states.
/// Every typed control and display makes its terminals with it, so that the
/// list of types is written once.
///
/// # Arguments
///
/// * `make`  - The control's own `const fn`, from a [`Kind`] to its
///             terminals of that kind.
/// * `count` - How many terminals it has.
///
/// The module it is used in has `TERMINALS`, its type's own terminals of
/// [`Kind::Stated`], which a type outside the list is given.
macro_rules! typed_terminals {
    ($make:ident, $count:literal) => {
        /// A component's terminals, carrying the type it states.
        ///
        /// # Arguments
        ///
        /// * `basic` - Its `value_type`, one of
        ///             [`typed::VALUE_TYPES`](super::typed::VALUE_TYPES).
        ///
        /// # Returns
        ///
        /// Its terminals, of that type; `TERMINALS` for any other.
        pub fn terminals(basic: Basic) -> &'static [Terminal] {
            const BOOLEAN: [Terminal; $count] =
                $make(Kind::Typed(Basic::Boolean));
            const U8: [Terminal; $count] = $make(Kind::Typed(Basic::U8));
            const U16: [Terminal; $count] = $make(Kind::Typed(Basic::U16));
            const U32: [Terminal; $count] = $make(Kind::Typed(Basic::U32));
            const U64: [Terminal; $count] = $make(Kind::Typed(Basic::U64));
            const I8: [Terminal; $count] = $make(Kind::Typed(Basic::I8));
            const I16: [Terminal; $count] = $make(Kind::Typed(Basic::I16));
            const I32: [Terminal; $count] = $make(Kind::Typed(Basic::I32));
            const I64: [Terminal; $count] = $make(Kind::Typed(Basic::I64));
            const F32: [Terminal; $count] = $make(Kind::Typed(Basic::F32));
            const F64: [Terminal; $count] = $make(Kind::Typed(Basic::F64));
            match basic {
                Basic::Boolean => &BOOLEAN,
                Basic::U8 => &U8,
                Basic::U16 => &U16,
                Basic::U32 => &U32,
                Basic::U64 => &U64,
                Basic::I8 => &I8,
                Basic::I16 => &I16,
                Basic::I32 => &I32,
                Basic::I64 => &I64,
                Basic::F32 => &F32,
                Basic::F64 => &F64,
                _ => TERMINALS,
            }
        }
    };
}
pub(crate) use typed_terminals;

#[cfg(test)]
mod tests {
    use super::*;

    /// A terminal is a component's name, a dot and a terminal's, and nothing
    /// else is.
    #[test]
    fn a_terminal_is_two_names_and_a_dot() {
        let at = At::parse("connects", " zone.temperature ").expect("reads");
        assert_eq!(at.component, "zone");
        assert_eq!(at.terminal, "temperature");
        assert_eq!(at.to_string(), "zone.temperature");
        // A structure's masses have a dot in their names, so the terminal
        // is after the last one.
        let at = At::parse("connects", "bus.+x.temperature").expect("reads");
        assert_eq!(at.component, "bus.+x");
        assert_eq!(at.terminal, "temperature");
        for said in ["zone", ".on", "heater.", "a.b.", ""] {
            let why = At::parse("connects", said).expect_err(said);
            assert!(why.contains("joined by a dot"), "{said}: {why}");
        }
    }
}

#[cfg(test)]
mod said_tests {
    use super::*;

    /// A decision is said by its name, or in its own words where it has
    /// them, and anything but `1` or `0` is not said at all.
    #[test]
    fn a_decision_is_said_as_its_state() {
        let landed = Terminal::output("landed", Kind::Decision);
        assert_eq!(landed.said(b"1").as_deref(), Some("landed"));
        assert_eq!(landed.said(b"0").as_deref(), Some("not landed"));
        assert_eq!(landed.said(b"2"), None);
        assert_eq!(landed.said(b"10"), None);
        let contact = landed.said_as("contact", "no contact");
        assert_eq!(contact.said(b"1").as_deref(), Some("contact"));
        assert_eq!(contact.said(b"0").as_deref(), Some("no contact"));
    }

    /// A value, and records with no words of their own, are left to the
    /// panel.
    #[test]
    fn values_and_plain_records_are_not_said() {
        let value = Terminal::output("x", Kind::Value(Unit::Metre));
        assert_eq!(value.said(b"1"), None);
        let sky = Terminal::output("sky", Kind::Records);
        assert_eq!(sky.said(&[0; 16]), None);
    }
}

/// Keeps a terminal's name that a file gives, a selector switch's position,
/// for as long as the program runs, so that its terminal is as fixed as any
/// type's own: each name once, however often a file naming it is read
/// again, as an editor does with every change. What it keeps is so bounded
/// by the names people write: it is made as a file is read, and as an
/// editor works out a component's terminals from the settings it holds
/// (see `super::terminals_stated`), each a value taken when it was done
/// being typed, not a keystroke at a time; never while a world runs.
///
/// # Arguments
///
/// * `name` - The name.
///
/// # Returns
///
/// The name, kept.
pub fn intern(name: &str) -> &'static str {
    use std::collections::BTreeSet;
    use tcsos::sync::{Mutex, PoisonError};
    // Every name kept so far. A Mutex, so that files read on several
    // threads at once each find or keep a name safely.
    static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(kept) = names.get(name) {
        return kept;
    }
    let kept: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.insert(kept);
    kept
}
