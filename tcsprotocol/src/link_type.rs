//! The type a link between two nodes carries.
//!
//! Every type a link can carry is stated once, in
//! `tcsprotocol/xtce/types.xtce`: the whole numbers, `boolean`, one value
//! type per unit, and bounded strings and bytes. A terminal of a node carries
//! one of them, or a structure of them that its configuration writes, and a
//! link is valid only where the types its two ends state are the same. This is
//! where a configuration's name for a type is read and written;
//! [`crate::graph::link_types`] says which type each terminal of each node
//! carries, and checks each link. See "Typed links" in
//! `docs/tcspecial-design.rst`.

use crate::unit::Unit;
use std::fmt;

/// The most fields a structure may have, so that a datum of one is of a size
/// known before anything runs.
pub const MOST_FIELDS: usize = 16;

/// One of the types `types.xtce` states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Basic {
    /// An unsigned whole number of 8 bits.
    U8,
    /// An unsigned whole number of 16 bits.
    U16,
    /// An unsigned whole number of 32 bits.
    U32,
    /// An unsigned whole number of 64 bits.
    U64,
    /// A signed whole number of 8 bits.
    I8,
    /// A signed whole number of 16 bits.
    I16,
    /// A signed whole number of 32 bits.
    I32,
    /// A signed whole number of 64 bits.
    I64,
    /// True or false, one byte, 1 or 0.
    Boolean,
    /// An IEEE 754 float of 32 bits.
    F32,
    /// An IEEE 754 float of 64 bits.
    F64,
    /// A value in a unit: a 32-bit count of the unit's step.
    Value(Unit),
    /// UTF-8 text, at most the bytes its most says: `string(64)`. `None` is
    /// a string that states no most, which is warned of, and held to the
    /// most any datum may be.
    String(Option<u32>),
    /// Opaque data, at most the bytes its most says: `bytes(256)`, `None`
    /// as for a string.
    Bytes(Option<u32>),
}

/// The whole numbers, with their names, in the order they are listed.
const WHOLE: [(Basic, &str); 8] = [
    (Basic::U8, "u8"),
    (Basic::U16, "u16"),
    (Basic::U32, "u32"),
    (Basic::U64, "u64"),
    (Basic::I8, "i8"),
    (Basic::I16, "i16"),
    (Basic::I32, "i32"),
    (Basic::I64, "i64"),
];

impl Basic {
    /// Reads a type's name as a configuration writes it.
    ///
    /// # Arguments
    ///
    /// * `said` - The name: `u8`, `boolean`, `kelvin`, `string(64)`.
    ///
    /// # Returns
    ///
    /// The type, or `None` for a name that is no type's.
    pub fn of(said: &str) -> Option<Basic> {
        if let Some((name, most)) = said.split_once('(') {
            // Read as written, `string(64)`: no space inside the
            // parentheses or before them, and digits only.
            let most = most.strip_suffix(')')?;
            if most.is_empty() || !most.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let most = most.parse::<u32>().ok().filter(|most| *most > 0)?;
            return match name {
                "string" => Some(Basic::String(Some(most))),
                "bytes" => Some(Basic::Bytes(Some(most))),
                _ => None,
            };
        }
        match said {
            "boolean" => Some(Basic::Boolean),
            "f32" => Some(Basic::F32),
            "f64" => Some(Basic::F64),
            "string" => Some(Basic::String(None)),
            "bytes" => Some(Basic::Bytes(None)),
            _ => WHOLE
                .iter()
                .find(|(_, name)| *name == said)
                .map(|(basic, _)| *basic)
                .or_else(|| Unit::of_type_name(said).map(Basic::Value)),
        }
    }

    /// Names this type's kind as a configuration writes it, without a
    /// string's or bytes' most, which its [`fmt::Display`] adds.
    ///
    /// # Returns
    ///
    /// The name: `u8`, `boolean`, `kelvin`, `string`.
    pub fn name(self) -> &'static str {
        match self {
            Basic::Boolean => "boolean",
            Basic::F32 => "f32",
            Basic::F64 => "f64",
            Basic::String(_) => "string",
            Basic::Bytes(_) => "bytes",
            Basic::Value(unit) => unit.type_name(),
            whole => {
                WHOLE
                    .iter()
                    .find(|(basic, _)| *basic == whole)
                    .expect("every whole number is listed")
                    .1
            }
        }
    }

    /// Says whether this is a float, `f32` or `f64`.
    pub fn is_float(self) -> bool {
        matches!(self, Basic::F32 | Basic::F64)
    }

    /// Says whether this is a whole number.
    pub fn is_whole(self) -> bool {
        WHOLE.iter().any(|(basic, _)| *basic == self)
    }

    /// Says how many bits a whole number of this type holds.
    ///
    /// # Returns
    ///
    /// The bits, or `None` for a type that is not a whole number.
    pub fn bits(self) -> Option<u32> {
        match self {
            Basic::U8 | Basic::I8 => Some(8),
            Basic::U16 | Basic::I16 => Some(16),
            Basic::U32 | Basic::I32 => Some(32),
            Basic::U64 | Basic::I64 => Some(64),
            _ => None,
        }
    }

    /// The type of a set of GPIO lines: the narrowest unsigned whole number
    /// with a bit for each.
    ///
    /// # Arguments
    ///
    /// * `count` - How many lines, one to 64.
    ///
    /// # Returns
    ///
    /// `u8`, `u16`, `u32` or `u64`.
    pub fn lines(count: usize) -> Basic {
        match count {
            0..=8 => Basic::U8,
            9..=16 => Basic::U16,
            17..=32 => Basic::U32,
            _ => Basic::U64,
        }
    }

    /// Says the most a string or bytes may hold, where it states one.
    ///
    /// # Returns
    ///
    /// The bytes, or `None` for any other type, and for a string or bytes
    /// that states no most.
    pub fn most(self) -> Option<usize> {
        match self {
            Basic::String(most) | Basic::Bytes(most) => {
                most.map(|most| most as usize)
            }
            _ => None,
        }
    }

    /// Says whether this is a string or bytes that states no most: one that
    /// is warned of, as nothing then says how large a datum of it may be.
    ///
    /// # Returns
    ///
    /// True for `string` or `bytes` alone.
    pub fn is_unbounded(self) -> bool {
        matches!(self, Basic::String(None) | Basic::Bytes(None))
    }

    /// Says how many bytes a datum of this type is, where every datum of it
    /// is as long as every other.
    ///
    /// # Returns
    ///
    /// The width, or `None` for a string or bytes, whose length is the
    /// datum's own.
    pub fn width(self) -> Option<usize> {
        match self {
            Basic::Boolean => Some(1),
            Basic::F32 => Some(4),
            Basic::F64 => Some(8),
            Basic::Value(_) => Some(4),
            Basic::String(_) | Basic::Bytes(_) => None,
            whole => whole.bits().map(|bits| bits as usize / 8),
        }
    }

    /// Lists every type's name, for a complaint.
    ///
    /// # Returns
    ///
    /// The names, separated by commas, in the order `types.xtce` gives them.
    pub fn every_name() -> String {
        let mut names: Vec<&str> =
            WHOLE.iter().map(|(_, name)| *name).collect();
        names.push("boolean");
        names.push("f32");
        names.push("f64");
        names.extend(Unit::ALL.iter().map(|unit| unit.type_name()));
        names.push("string(<most>)");
        names.push("bytes(<most>)");
        names.join(", ")
    }
}

/// The type a terminal carries: one of `types.xtce`'s, or a structure of
/// them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LinkType {
    Basic(Basic),
    /// Named fields, in the order they are written, at most [`MOST_FIELDS`]
    /// of them.
    Structure(Vec<(String, Basic)>),
}

impl LinkType {
    /// Reads a type as a configuration writes it: a type's name, or a
    /// structure's fields, `x: i16, y: i16, z: i16`.
    ///
    /// # Arguments
    ///
    /// * `said` - What the configuration wrote.
    ///
    /// # Returns
    ///
    /// The type.
    ///
    /// # Errors
    ///
    /// A message for a name that is no type's, a field with no name or a
    /// name used twice, and a structure of more than [`MOST_FIELDS`].
    pub fn of(said: &str) -> Result<LinkType, String> {
        // Read as written: a space after a comma or a colon is the
        // notation's own, and a space around the whole is refused.
        if said.trim() != said {
            return Err(format!(
                "\"{said}\" has a space, a tab or a line break around it; \
                 take it out, as \"{}\"",
                said.trim()
            ));
        }
        if !said.contains(':') {
            return Basic::of(said).map(LinkType::Basic).ok_or_else(|| {
                format!(
                    "\"{said}\" is not a type. The types are {}, or a \
                     structure of them written as name: type, name: type",
                    Basic::every_name()
                )
            });
        }
        let mut fields: Vec<(String, Basic)> = Vec::new();
        for field in said.split(',') {
            let Some((name, kind)) = field.split_once(':') else {
                return Err(format!(
                    "\"{}\" is not a field of a structure: write it as \
                     name: type",
                    field.trim()
                ));
            };
            let (name, kind) = (name.trim(), kind.trim());
            if name.is_empty()
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Err(format!(
                    "\"{name}\" is not a field's name: a name is letters, \
                     digits and underscores"
                ));
            }
            if fields.iter().any(|(seen, _)| seen == name) {
                return Err(format!(
                    "the structure names \"{name}\" twice: each field has a \
                     name of its own"
                ));
            }
            let Some(basic) = Basic::of(kind) else {
                return Err(format!(
                    "field \"{name}\" is of \"{kind}\", which is not a type. \
                     The types are {}",
                    Basic::every_name()
                ));
            };
            if basic.width().is_none() {
                return Err(format!(
                    "field \"{name}\" is of {kind}, whose length is its own: \
                     a structure's fields are each of a fixed width, so that \
                     where one ends is known"
                ));
            }
            fields.push((name.to_string(), basic));
        }
        if fields.len() > MOST_FIELDS {
            return Err(format!(
                "the structure has {} fields, and one may have at most \
                 {MOST_FIELDS}",
                fields.len()
            ));
        }
        Ok(LinkType::Structure(fields))
    }

    /// Says whether these bytes are a datum of this type, as it travels
    /// between two nodes: its own layout, most significant byte first, and
    /// for a string or bytes its contents alone, the datum's length being
    /// theirs. Allocates nothing unless it refuses.
    ///
    /// # Arguments
    ///
    /// * `data` - The datum.
    ///
    /// # Returns
    ///
    /// Nothing, where they are one.
    ///
    /// # Errors
    ///
    /// A message saying what the datum should have been: a width it is not,
    /// a boolean that is neither 1 nor 0, text that is not UTF-8, or more
    /// than a string or bytes may hold.
    pub fn accepts(&self, data: &[u8]) -> Result<(), String> {
        let fields: &[(String, Basic)] = match self {
            LinkType::Structure(fields) => fields,
            LinkType::Basic(basic) => {
                return basic_accepts(*basic, data);
            }
        };
        let width = self.width().unwrap_or(0);
        if data.len() != width {
            return Err(format!(
                "a {self} is {width} bytes and {} arrived",
                data.len()
            ));
        }
        let mut at = 0;
        for (name, basic) in fields {
            let wide = basic.width().unwrap_or(0);
            basic_accepts(*basic, &data[at..at + wide])
                .map_err(|why| format!("field {name}: {why}"))?;
            at += wide;
        }
        Ok(())
    }

    /// Says how many bytes a datum of this type is, as it travels: a basic
    /// type's width, or a structure's fields' widths added up, each field
    /// following the one before with nothing between them.
    ///
    /// The one statement of a structure's width, which [`LinkType::accepts`]
    /// holds a datum to and `tcs-verify --summary` counts a link's bytes by.
    ///
    /// # Returns
    ///
    /// The width, or `None` for a string or bytes, whose length is the
    /// datum's own.
    pub fn width(&self) -> Option<usize> {
        match self {
            LinkType::Basic(basic) => basic.width(),
            // A field of no fixed width is refused where a structure is
            // read, so every field here has one.
            LinkType::Structure(fields) => Some(
                fields
                    .iter()
                    .map(|(_, basic)| basic.width().unwrap_or(0))
                    .sum(),
            ),
        }
    }

    /// Says what unit a datum of this type is in.
    ///
    /// # Returns
    ///
    /// The unit, for a value type; `None` for anything else.
    pub fn unit(&self) -> Option<Unit> {
        match self {
            LinkType::Basic(Basic::Value(unit)) => Some(*unit),
            _ => None,
        }
    }
}

/// The most a string or bytes may hold, whatever its own most says: the
/// most any datum may be, `crate::graph::largest::MOST_ANY`.
const MOST_BYTES: usize = crate::graph::largest::MOST_ANY;

/// How many bytes the count is that a string or bytes is sent after where
/// it is XTCE-encoded: a 32-bit count of its bytes, most significant first,
/// as `types.xtce` states it.
pub const COUNT_BYTES: usize = 4;

/// The most bytes a count in groups of seven bits takes: the count of the
/// largest datum there is, one UDP datagram over IPv6
/// ([`crate::graph::largest::MOST_ANY`]), in three groups. A buffer for a
/// datum and its count is sized by it.
pub const MOST_GROUP_BYTES: usize = 3;

// Three groups of seven bits hold the largest datum's count.
const _: () =
    assert!(crate::graph::largest::MOST_ANY < 1 << (7 * MOST_GROUP_BYTES));

impl LinkType {
    /// Says whether a datum of this type is sent the ground after a count
    /// of its bytes: a string's or bytes', whose length its type does not
    /// give. Between nodes nothing is counted, a datum's length being the
    /// delivery's.
    ///
    /// # Returns
    ///
    /// True for a string and bytes.
    pub fn is_counted(&self) -> bool {
        matches!(self, LinkType::Basic(Basic::String(_) | Basic::Bytes(_)))
    }

    /// Says whether this is a string or bytes that states no most: see
    /// [`Basic::is_unbounded`].
    ///
    /// # Returns
    ///
    /// True for `string` or `bytes` alone.
    pub fn is_unbounded(&self) -> bool {
        matches!(self, LinkType::Basic(basic) if basic.is_unbounded())
    }
}

/// How a string's or bytes' count is written, as it is sent the ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Count {
    /// As XTCE encodes it, where the ground decodes what it is sent by
    /// XTCE: 32 bits, most significant first ([`COUNT_BYTES`]).
    Xtce,
    /// In groups of seven bits, least significant first, each in a byte
    /// whose top bit says another follows: unsigned LEB128, in as few bytes
    /// as hold it -- one for a count below 128, two below 16,384, and three
    /// for any datum there is.
    /// Where the ground reads what it is sent by no XTCE.
    Groups,
}

/// Writes a string or bytes as it is sent the ground: the count of its
/// bytes, and them.
///
/// # Arguments
///
/// * `data`  - The datum.
/// * `count` - How the count is written.
/// * `out`   - Where it is written, emptied first; it allocates nothing
///             where it has room.
///
/// # Errors
///
/// A message for a datum too long for its count.
pub fn counted(
    data: &[u8],
    count: Count,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    let length = u32::try_from(data.len())
        .map_err(|_| format!("{} bytes are too many to count", data.len()))?;
    out.clear();
    match count {
        Count::Xtce => out.extend_from_slice(&length.to_be_bytes()),
        Count::Groups => {
            leb128::write::unsigned(out, u64::from(length))
                .map_err(|why| format!("the count: {why}"))?;
        }
    }
    out.extend_from_slice(data);
    Ok(())
}

/// Reads a string or bytes as the ground is sent it: the count of its bytes,
/// and them.
///
/// # Arguments
///
/// * `packet` - What arrived.
/// * `count`  - How the count is written.
///
/// # Returns
///
/// Where the datum starts in `packet`, after its count, and so the datum is
/// the rest.
///
/// # Errors
///
/// A message where there is no count, it is written in more bytes than it
/// needs, or it does not say how many bytes follow it.
pub fn uncounted(packet: &[u8], count: Count) -> Result<usize, String> {
    let (length, start) = match count {
        Count::Xtce => {
            let (said, _) =
                packet.split_first_chunk::<COUNT_BYTES>().ok_or_else(|| {
                    format!(
                        "{} bytes arrived, and a string or bytes is sent \
                         after a {COUNT_BYTES}-byte count",
                        packet.len()
                    )
                })?;
            (u64::from(u32::from_be_bytes(*said)), COUNT_BYTES)
        }
        Count::Groups => {
            let mut rest = packet;
            let length = leb128::read::unsigned(&mut rest).map_err(|why| {
                format!("the count before a string or bytes: {why}")
            })?;
            let start = packet.len() - rest.len();
            // A count in more bytes than it needs ends in a group of
            // nought, which the shortest never does but where it is the
            // count nought, one byte.
            if start > 1 && packet[start - 1] == 0 {
                return Err(format!(
                    "the count {length} is written in {start} bytes, and \
                     it is written in as few as hold it"
                ));
            }
            (length, start)
        }
    };
    let follow = packet.len() - start;
    if length != follow as u64 {
        return Err(format!(
            "the count says {length} bytes and {follow} follow it"
        ));
    }
    Ok(start)
}

/// Says whether these bytes are a datum of one of `types.xtce`'s types: see
/// [`LinkType::accepts`].
///
/// # Arguments
///
/// * `basic` - The type.
/// * `data`  - The datum.
///
/// # Returns
///
/// Nothing, where they are one.
///
/// # Errors
///
/// A message saying what the datum should have been.
fn basic_accepts(basic: Basic, data: &[u8]) -> Result<(), String> {
    match basic.width() {
        Some(width) if data.len() != width => Err(format!(
            "a {} is {width} bytes and {} arrived",
            basic.name(),
            data.len()
        )),
        Some(_) if basic == Basic::Boolean && data[0] > 1 => {
            Err(format!("a boolean is 1 or 0 and {} arrived", data[0]))
        }
        Some(_) => Ok(()),
        None if data.len() > basic.most().unwrap_or(MOST_BYTES) => {
            Err(format!(
                "a {basic} holds at most {} bytes and {} arrived",
                basic.most().unwrap_or(MOST_BYTES),
                data.len()
            ))
        }
        None if matches!(basic, Basic::String(_))
            && std::str::from_utf8(data).is_err() =>
        {
            Err("a string is UTF-8 text, and what arrived is not".to_string())
        }
        None => Ok(()),
    }
}

impl fmt::Display for Basic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.most() {
            Some(most) => write!(f, "{}({most})", self.name()),
            None => f.write_str(self.name()),
        }
    }
}

impl fmt::Display for LinkType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkType::Basic(basic) => write!(f, "{basic}"),
            LinkType::Structure(fields) => {
                let said: Vec<String> = fields
                    .iter()
                    .map(|(name, basic)| format!("{name}: {basic}"))
                    .collect();
                f.write_str(&said.join(", "))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A string or bytes is counted to the ground either way and read back,
    /// and a count that does not say what follows, or says it in more bytes
    /// than it needs, is refused.
    #[test]
    fn a_count_is_written_and_read_back() {
        assert!(LinkType::of("bytes").expect("a type").is_counted());
        assert!(LinkType::of("string").expect("a type").is_counted());
        assert!(!LinkType::of("u32").expect("a type").is_counted());
        let mut out = Vec::new();
        counted(b"ping", Count::Xtce, &mut out).expect("counted");
        assert_eq!(out, b"\0\0\0\x04ping");
        assert_eq!(uncounted(&out, Count::Xtce), Ok(4));
        counted(b"ping", Count::Groups, &mut out).expect("counted");
        assert_eq!(out, b"\x04ping");
        assert_eq!(uncounted(&out, Count::Groups), Ok(1));
        let long = vec![7u8; 300];
        counted(&long, Count::Groups, &mut out).expect("counted");
        // 300 is 0b10_0101100: 44 with the top bit set, then 2.
        assert_eq!(&out[..2], [0xac, 0x02]);
        assert_eq!(uncounted(&out, Count::Groups), Ok(2));
        assert!(uncounted(b"\0\0\0\x05ping", Count::Xtce).is_err());
        assert!(uncounted(b"\0\0", Count::Xtce).is_err());
        assert!(uncounted(b"\x05ping", Count::Groups).is_err());
        assert!(uncounted(b"\x84\x00ping", Count::Groups).is_err());
        assert!(uncounted(b"\x80", Count::Groups).is_err());
        assert!(uncounted(b"", Count::Groups).is_err());
        counted(b"", Count::Groups, &mut out).expect("counted");
        assert_eq!(out, b"\0");
        assert_eq!(uncounted(&out, Count::Groups), Ok(1));
    }

    /// Every type's name reads back as that type.
    #[test]
    fn every_name_reads_back() {
        for name in Basic::every_name().split(", ") {
            let name = name.replace("<most>", "64");
            let basic = Basic::of(&name).expect(&name);
            assert_eq!(basic.to_string(), name);
        }
        assert_eq!(Basic::of("kelvin"), Some(Basic::Value(Unit::Kelvin)));
        assert_eq!(Basic::of("K"), None);
        // Read as written: no space in or around a bound, and no sign.
        assert!(Basic::of("string(64)").is_some());
        for wrong in
            ["string( 64)", "string(64 )", "string (64)", "string(+64)"]
        {
            assert_eq!(Basic::of(wrong), None, "{wrong}");
        }
    }

    /// A structure is read field by field, and said back the same.
    #[test]
    fn a_structure_reads_and_says_itself() {
        let imu = LinkType::of("x: i16, y: i16,z:i16").expect("a structure");
        // Read as written: a space around the whole is refused, while one
        // after a comma or a colon is the format's own layout.
        assert!(LinkType::of(" x: i16").is_err());
        assert!(LinkType::of("x: i16 ").is_err());
        assert_eq!(imu.to_string(), "x: i16, y: i16, z: i16");
        for bad in ["x: furlong", "x: i16, x: u8", ": u8", "x y: u8"] {
            LinkType::of(bad).expect_err(bad);
        }
        let many: Vec<String> =
            (0..=MOST_FIELDS).map(|n| format!("f{n}: u8")).collect();
        LinkType::of(&many.join(", ")).expect_err("seventeen fields");
    }

    /// A datum is its type's width, a boolean is 1 or 0, and a structure is
    /// its fields one after another.
    #[test]
    fn a_datum_is_its_types_layout() {
        let of = |said: &str| LinkType::of(said).expect(said);
        assert!(of("u16").accepts(&[1, 2]).is_ok());
        assert!(of("u16").accepts(&[1, 2, 3]).is_err());
        assert!(of("kelvin").accepts(&[0, 0, 0, 1]).is_ok());
        assert!(of("boolean").accepts(&[1]).is_ok());
        assert!(of("boolean").accepts(&[2]).is_err());
        assert!(of("string").accepts(b"ping #1").is_ok());
        assert!(of("string").accepts(&[0xff]).is_err());
        let most = crate::graph::largest::MOST_ANY;
        assert!(of("bytes").accepts(&vec![0xff; most]).is_ok());
        assert!(of("bytes").accepts(&vec![0xff; most + 1]).is_err());
        assert!(of("bytes(4)").accepts(&[0xff; 4]).is_ok());
        assert!(of("bytes(4)").accepts(&[0xff; 5]).is_err());
        assert!(of("string(3)").accepts(b"abcd").is_err());
        let imu = of("x: i16, y: i16, on: boolean");
        assert!(imu.accepts(&[0, 1, 0, 2, 1]).is_ok());
        assert!(imu.accepts(&[0, 1, 0, 2, 7]).is_err());
        LinkType::of("x: i16, name: string").expect_err("no strings");
    }

    /// A string or bytes states its most in brackets, a whole number more
    /// than nought, and one that states none is unbounded.
    #[test]
    fn a_string_or_bytes_states_its_most() {
        assert_eq!(Basic::of("string(64)"), Some(Basic::String(Some(64))));
        assert_eq!(Basic::of("bytes(256)"), Some(Basic::Bytes(Some(256))));
        assert_eq!(Basic::of("bytes"), Some(Basic::Bytes(None)));
        for bad in ["string(0)", "string(-1)", "bytes(x)", "u8(4)", "bytes(4"] {
            assert_eq!(Basic::of(bad), None, "{bad}");
        }
        assert!(Basic::Bytes(None).is_unbounded());
        assert!(!Basic::Bytes(Some(8)).is_unbounded());
        assert!(!Basic::U8.is_unbounded());
        assert_eq!(Basic::String(Some(64)).most(), Some(64));
        assert_eq!(LinkType::of("bytes(8)").unwrap().to_string(), "bytes(8)");
    }

    /// A set of lines is the narrowest whole number with room for them.
    #[test]
    fn lines_take_the_narrowest_number() {
        assert_eq!(Basic::lines(1), Basic::U8);
        assert_eq!(Basic::lines(8), Basic::U8);
        assert_eq!(Basic::lines(9), Basic::U16);
        assert_eq!(Basic::lines(33), Basic::U64);
    }
}
