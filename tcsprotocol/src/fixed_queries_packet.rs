// @generated automatically by tcs-xtce from tcsprotocol/xtce/fixed-
// queries.xtce (SpaceSystem 'TcsFixedQueries').
// Any changes made to this file will be lost when it is regenerated;
// change the XTCE document instead and rerun `tcs-xtce`.
// tcs-xtce: https://github.com/vomlehn/tcs-xtce
// Runtime crate: https://crates.io/crates/tcsxtce
// Open XTCE issues resolved with --resolve-open=unlisted-enum:accept
//! Packet codecs for the `TcsFixedQueries` mission.
//!
//! Generated with `--dynamic-allocations false`: arrays, strings and binary
//! fields have fixed capacities, and decoding, encoding and describing a
//! packet never allocate.
#![allow(
    dead_code,
    unused_imports,
    unused_variables,
    unused_assignments,
    unused_mut,
    unreachable_code,
    unused_parens,
    clippy::all
)]

use std::fmt::{self, Write as _};
use tcsxtce::packet::{
    self as pk, BitReader, BitWriter, IntEncoding, Packet, PacketError, Result,
    StringSpec,
};

/// Enumeration `/TcsFixedQueries/StatusType`; holds the raw value, which only
/// `--resolve-open unlisted-enum:accept` lets be one no label lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct StatusType(pub i64);

impl StatusType {
    pub const SUCCESS: Self = Self(0);
    pub const FAILURE: Self = Self(1);
    pub const INVALID_COMMAND: Self = Self(2);
    pub const INVALID_PARAMETER: Self = Self(3);
    pub const NOT_ARMED: Self = Self(4);
    pub const NOT_FOUND: Self = Self(5);
    pub const STALE: Self = Self(9);
    pub const UNMATCHED: Self = Self(10);

    /// Names this value of enumeration `/TcsFixedQueries/StatusType`.
    ///
    /// # Returns
    ///
    /// The value's label, or `None` if the enumeration doesn't list it.
    pub fn label(self) -> Option<&'static str> {
        match self.0 {
            0 => Some("Success"),
            1 => Some("Failure"),
            2 => Some("InvalidCommand"),
            3 => Some("InvalidParameter"),
            4 => Some("NotArmed"),
            5 => Some("NotFound"),
            9 => Some("Stale"),
            10 => Some("Unmatched"),
            _ => None,
        }
    }
}

impl fmt::Display for StatusType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.label() {
            Some(l) => f.write_str(l),
            None => write!(f, "{}", self.0),
        }
    }
}

/// The functions the application supplies for the document's custom
/// algorithms: set them before decoding or encoding a packet that needs
/// them, or it fails with `NoAlgorithm`.
pub mod hooks {}

/// The alarm state of each value whose alarms depend on earlier
/// samples, which the packets' `monitor()` reads and updates: one
/// for each element of a value in an array, all made at setup.
#[derive(Debug, Clone)]
pub struct AlarmMonitor {}

impl Default for AlarmMonitor {
    fn default() -> Self {
        Self {}
    }
}

/// Sequence container `/TcsFixedQueries/QueryVersionAnswer`.
///
/// Fixed by its inheritance: `Opcode` = 5.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueryVersionAnswer {
    /// `/TcsFixedQueries/Sequence` (/TcsFixedQueries/U32Type)
    pub sequence: u32,
    /// `/TcsFixedQueries/Status` (/TcsFixedQueries/StatusType)
    pub status: StatusType,
    /// `/TcsFixedQueries/Timestamp` (/TcsFixedQueries/U64Type)
    pub timestamp: u64,
    /// `/TcsFixedQueries/Major` (/TcsFixedQueries/U8Type)
    pub major: u8,
    /// `/TcsFixedQueries/Minor` (/TcsFixedQueries/U8Type)
    pub minor: u8,
    /// `/TcsFixedQueries/Patch` (/TcsFixedQueries/U8Type)
    pub patch: u8,
}

impl QueryVersionAnswer {
    /// The most alarms the packet gives: one for each value with an
    /// alarm in no array, and the largest count of each array's
    /// elements with one.
    pub const ALARMS: usize = 0;

    /// Evaluates the alarms of this `/TcsFixedQueries/QueryVersionAnswer`
    /// packet's values. Alarms that depend on earlier samples count only this
    /// one (see `monitor`). Each value with an alarm, a field or a member or
    /// element of one, gives one: a value in no array always one, with no level
    /// when it is absent; an array's elements one each for those decoded, none
    /// when the array is absent. A value whose parameter's ValidityCondition
    /// doesn't hold has no level, and the monitor neither counts nor records
    /// it.
    ///
    /// # Arguments
    ///
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn alarms<const N: usize>(&self, out: &mut pk::Alarms<N>) {
        let () = pk::Room::<N, 0>::CHECK;
        out.clear();
    }

    /// Evaluates the alarms of this `/TcsFixedQueries/QueryVersionAnswer`
    /// packet's values like `alarms()`, counting the earlier samples for change
    /// ranges, minViolations and minConformance.
    ///
    /// # Arguments
    ///
    /// * `m`   - The state of the alarms that depend on earlier samples, which
    ///           the method reads and updates.
    /// * `t`   - This sample's time, in seconds.
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn monitor<const N: usize>(
        &self,
        m: &mut AlarmMonitor,
        t: f64,
        out: &mut pk::Alarms<N>,
    ) {
        let () = pk::Room::<N, 0>::CHECK;
        out.clear();
    }

    /// The number of MathAlgorithms this packet triggers.
    pub const ALGORITHMS: usize = 0;

    /// Evaluates the MathAlgorithms that a
    /// `/TcsFixedQueries/QueryVersionAnswer` packet triggers, from this one's
    /// values.
    ///
    /// # Returns
    ///
    /// The output of each, `None` when an input is absent or a custom
    /// algorithm's function isn't set or fails.
    pub fn algorithms(&self) -> pk::Outputs<0> {
        let mut o = pk::Outputs::new();
        o
    }

    /// The number of fields with a ValidityCondition.
    pub const VALIDITY: usize = 0;

    /// Evaluates the ValidityCondition of each of this
    /// `/TcsFixedQueries/QueryVersionAnswer` packet's fields that has one.
    ///
    /// # Returns
    ///
    /// Whether each holds, `None` when the field or a value the condition reads
    /// is absent.
    pub fn validity(&self) -> pk::Validities<0> {
        let mut v = pk::Validities::new();
        v
    }
}

impl Packet for QueryVersionAnswer {
    const NAME: &'static str = "/TcsFixedQueries/QueryVersionAnswer";
    const MAX_BYTES: usize = 17;

    fn decode_prefix(data: &[u8]) -> Result<(Self, usize)> {
        let mut r = BitReader::new(data);
        let v1 = r.be(8, "Opcode")? as u8;
        let v2 = r.be(32, "Sequence")? as u32;
        let v3 = StatusType(r.be(8, "Status")? as i64);
        let v4 = r.be(64, "Timestamp")? as u64;
        if !((v1 as i128) == 5) {
            return Err(PacketError::Mismatch {
                container: "/TcsFixedQueries/QueryVersionAnswer",
                criterion: "/TcsFixedQueries/Opcode == 5",
            });
        }
        let v5 = r.be(8, "Major")? as u8;
        let v6 = r.be(8, "Minor")? as u8;
        let v7 = r.be(8, "Patch")? as u8;
        Ok((
            QueryVersionAnswer {
                sequence: v2,
                status: v3,
                timestamp: v4,
                major: v5,
                minor: v6,
                patch: v7,
            },
            r.used(),
        ))
    }

    fn encode_into(&self, w: &mut BitWriter<'_>) -> Result<()> {
        w.be(8, pk::from_unsigned(5 as u64, 8, "Opcode")?)?;
        w.be(32, pk::from_unsigned(self.sequence as u64, 32, "Sequence")?)?;
        w.be(
            8,
            pk::from_signed(self.status.0, 8, IntEncoding::Unsigned, "Status")?,
        )?;
        w.be(
            64,
            pk::from_unsigned(self.timestamp as u64, 64, "Timestamp")?,
        )?;
        w.be(8, pk::from_unsigned(self.major as u64, 8, "Major")?)?;
        w.be(8, pk::from_unsigned(self.minor as u64, 8, "Minor")?)?;
        w.be(8, pk::from_unsigned(self.patch as u64, 8, "Patch")?)?;
        Ok(())
    }
}

impl fmt::Display for QueryVersionAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QueryVersionAnswer{")?;
        f.write_str("sequence=")?;
        write!(f, "{}", self.sequence)?;
        f.write_str(", status=")?;
        write!(f, "{}", self.status)?;
        f.write_str(", timestamp=")?;
        write!(f, "{}", self.timestamp)?;
        f.write_str(", major=")?;
        write!(f, "{}", self.major)?;
        f.write_str(", minor=")?;
        write!(f, "{}", self.minor)?;
        f.write_str(", patch=")?;
        write!(f, "{}", self.patch)?;
        f.write_char('}')
    }
}

/// Sequence container `/TcsFixedQueries/QueryStatusVersionAnswer`.
///
/// Fixed by its inheritance: `Opcode` = 6.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueryStatusVersionAnswer {
    /// `/TcsFixedQueries/Sequence` (/TcsFixedQueries/U32Type)
    pub sequence: u32,
    /// `/TcsFixedQueries/Status` (/TcsFixedQueries/StatusType)
    pub status: StatusType,
    /// `/TcsFixedQueries/Timestamp` (/TcsFixedQueries/U64Type)
    pub timestamp: u64,
    /// `/TcsFixedQueries/StatusVersion` (/TcsFixedQueries/U16Type)
    pub status_version: u16,
}

impl QueryStatusVersionAnswer {
    /// The most alarms the packet gives: one for each value with an
    /// alarm in no array, and the largest count of each array's
    /// elements with one.
    pub const ALARMS: usize = 0;

    /// Evaluates the alarms of this `/TcsFixedQueries/QueryStatusVersionAnswer`
    /// packet's values. Alarms that depend on earlier samples count only this
    /// one (see `monitor`). Each value with an alarm, a field or a member or
    /// element of one, gives one: a value in no array always one, with no level
    /// when it is absent; an array's elements one each for those decoded, none
    /// when the array is absent. A value whose parameter's ValidityCondition
    /// doesn't hold has no level, and the monitor neither counts nor records
    /// it.
    ///
    /// # Arguments
    ///
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn alarms<const N: usize>(&self, out: &mut pk::Alarms<N>) {
        let () = pk::Room::<N, 0>::CHECK;
        out.clear();
    }

    /// Evaluates the alarms of this `/TcsFixedQueries/QueryStatusVersionAnswer`
    /// packet's values like `alarms()`, counting the earlier samples for change
    /// ranges, minViolations and minConformance.
    ///
    /// # Arguments
    ///
    /// * `m`   - The state of the alarms that depend on earlier samples, which
    ///           the method reads and updates.
    /// * `t`   - This sample's time, in seconds.
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn monitor<const N: usize>(
        &self,
        m: &mut AlarmMonitor,
        t: f64,
        out: &mut pk::Alarms<N>,
    ) {
        let () = pk::Room::<N, 0>::CHECK;
        out.clear();
    }

    /// The number of MathAlgorithms this packet triggers.
    pub const ALGORITHMS: usize = 0;

    /// Evaluates the MathAlgorithms that a
    /// `/TcsFixedQueries/QueryStatusVersionAnswer` packet triggers, from this
    /// one's values.
    ///
    /// # Returns
    ///
    /// The output of each, `None` when an input is absent or a custom
    /// algorithm's function isn't set or fails.
    pub fn algorithms(&self) -> pk::Outputs<0> {
        let mut o = pk::Outputs::new();
        o
    }

    /// The number of fields with a ValidityCondition.
    pub const VALIDITY: usize = 0;

    /// Evaluates the ValidityCondition of each of this
    /// `/TcsFixedQueries/QueryStatusVersionAnswer` packet's fields that has
    /// one.
    ///
    /// # Returns
    ///
    /// Whether each holds, `None` when the field or a value the condition reads
    /// is absent.
    pub fn validity(&self) -> pk::Validities<0> {
        let mut v = pk::Validities::new();
        v
    }
}

impl Packet for QueryStatusVersionAnswer {
    const NAME: &'static str = "/TcsFixedQueries/QueryStatusVersionAnswer";
    const MAX_BYTES: usize = 16;

    fn decode_prefix(data: &[u8]) -> Result<(Self, usize)> {
        let mut r = BitReader::new(data);
        let v1 = r.be(8, "Opcode")? as u8;
        let v2 = r.be(32, "Sequence")? as u32;
        let v3 = StatusType(r.be(8, "Status")? as i64);
        let v4 = r.be(64, "Timestamp")? as u64;
        if !((v1 as i128) == 6) {
            return Err(PacketError::Mismatch {
                container: "/TcsFixedQueries/QueryStatusVersionAnswer",
                criterion: "/TcsFixedQueries/Opcode == 6",
            });
        }
        let v8 = r.be(16, "StatusVersion")? as u16;
        Ok((
            QueryStatusVersionAnswer {
                sequence: v2,
                status: v3,
                timestamp: v4,
                status_version: v8,
            },
            r.used(),
        ))
    }

    fn encode_into(&self, w: &mut BitWriter<'_>) -> Result<()> {
        w.be(8, pk::from_unsigned(6 as u64, 8, "Opcode")?)?;
        w.be(32, pk::from_unsigned(self.sequence as u64, 32, "Sequence")?)?;
        w.be(
            8,
            pk::from_signed(self.status.0, 8, IntEncoding::Unsigned, "Status")?,
        )?;
        w.be(
            64,
            pk::from_unsigned(self.timestamp as u64, 64, "Timestamp")?,
        )?;
        w.be(
            16,
            pk::from_unsigned(self.status_version as u64, 16, "StatusVersion")?,
        )?;
        Ok(())
    }
}

impl fmt::Display for QueryStatusVersionAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QueryStatusVersionAnswer{")?;
        f.write_str("sequence=")?;
        write!(f, "{}", self.sequence)?;
        f.write_str(", status=")?;
        write!(f, "{}", self.status)?;
        f.write_str(", timestamp=")?;
        write!(f, "{}", self.timestamp)?;
        f.write_str(", status_version=")?;
        write!(f, "{}", self.status_version)?;
        f.write_char('}')
    }
}

/// Meta-command `/TcsFixedQueries/QueryVersion`.
///
/// Fixed by its inheritance: `Opcode` = 5.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueryVersion {
    /// `/TcsFixedQueries/FixedQuery#Sequence` (/TcsFixedQueries/U32Arg)
    pub sequence: u32,
}

impl QueryVersion {
    /// The most alarms the packet gives: one for each value with an
    /// alarm in no array, and the largest count of each array's
    /// elements with one.
    pub const ALARMS: usize = 0;

    /// Evaluates the alarms of this `/TcsFixedQueries/QueryVersion` packet's
    /// values. Alarms that depend on earlier samples count only this one (see
    /// `monitor`). Each value with an alarm, a field or a member or element of
    /// one, gives one: a value in no array always one, with no level when it is
    /// absent; an array's elements one each for those decoded, none when the
    /// array is absent. A value whose parameter's ValidityCondition doesn't
    /// hold has no level, and the monitor neither counts nor records it.
    ///
    /// # Arguments
    ///
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn alarms<const N: usize>(&self, out: &mut pk::Alarms<N>) {
        let () = pk::Room::<N, 0>::CHECK;
        out.clear();
    }

    /// Evaluates the alarms of this `/TcsFixedQueries/QueryVersion` packet's
    /// values like `alarms()`, counting the earlier samples for change ranges,
    /// minViolations and minConformance.
    ///
    /// # Arguments
    ///
    /// * `m`   - The state of the alarms that depend on earlier samples, which
    ///           the method reads and updates.
    /// * `t`   - This sample's time, in seconds.
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn monitor<const N: usize>(
        &self,
        m: &mut AlarmMonitor,
        t: f64,
        out: &mut pk::Alarms<N>,
    ) {
        let () = pk::Room::<N, 0>::CHECK;
        out.clear();
    }

    /// The number of MathAlgorithms this packet triggers.
    pub const ALGORITHMS: usize = 0;

    /// Evaluates the MathAlgorithms that a `/TcsFixedQueries/QueryVersion`
    /// packet triggers, from this one's values.
    ///
    /// # Returns
    ///
    /// The output of each, `None` when an input is absent or a custom
    /// algorithm's function isn't set or fails.
    pub fn algorithms(&self) -> pk::Outputs<0> {
        let mut o = pk::Outputs::new();
        o
    }

    /// The number of fields with a ValidityCondition.
    pub const VALIDITY: usize = 0;

    /// Evaluates the ValidityCondition of each of this
    /// `/TcsFixedQueries/QueryVersion` packet's fields that has one.
    ///
    /// # Returns
    ///
    /// Whether each holds, `None` when the field or a value the condition reads
    /// is absent.
    pub fn validity(&self) -> pk::Validities<0> {
        let mut v = pk::Validities::new();
        v
    }
}

impl Packet for QueryVersion {
    const NAME: &'static str = "/TcsFixedQueries/QueryVersion";
    const MAX_BYTES: usize = 5;

    fn decode_prefix(data: &[u8]) -> Result<(Self, usize)> {
        let mut r = BitReader::new(data);
        let v9 = r.be(8, "Opcode")? as u8;
        let v10 = r.be(32, "Sequence")? as u32;
        if !((v9 as i128) == 5) {
            return Err(PacketError::Mismatch {
                container: "/TcsFixedQueries/QueryVersion",
                criterion: "Opcode = 5",
            });
        }
        Ok((QueryVersion { sequence: v10 }, r.used()))
    }

    fn encode_into(&self, w: &mut BitWriter<'_>) -> Result<()> {
        w.be(8, pk::from_unsigned(5 as u64, 8, "Opcode")?)?;
        w.be(32, pk::from_unsigned(self.sequence as u64, 32, "Sequence")?)?;
        Ok(())
    }
}

impl fmt::Display for QueryVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QueryVersion{")?;
        f.write_str("sequence=")?;
        write!(f, "{}", self.sequence)?;
        f.write_char('}')
    }
}

/// Meta-command `/TcsFixedQueries/QueryStatusVersion`.
///
/// Fixed by its inheritance: `Opcode` = 6.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueryStatusVersion {
    /// `/TcsFixedQueries/FixedQuery#Sequence` (/TcsFixedQueries/U32Arg)
    pub sequence: u32,
}

impl QueryStatusVersion {
    /// The most alarms the packet gives: one for each value with an
    /// alarm in no array, and the largest count of each array's
    /// elements with one.
    pub const ALARMS: usize = 0;

    /// Evaluates the alarms of this `/TcsFixedQueries/QueryStatusVersion`
    /// packet's values. Alarms that depend on earlier samples count only this
    /// one (see `monitor`). Each value with an alarm, a field or a member or
    /// element of one, gives one: a value in no array always one, with no level
    /// when it is absent; an array's elements one each for those decoded, none
    /// when the array is absent. A value whose parameter's ValidityCondition
    /// doesn't hold has no level, and the monitor neither counts nor records
    /// it.
    ///
    /// # Arguments
    ///
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn alarms<const N: usize>(&self, out: &mut pk::Alarms<N>) {
        let () = pk::Room::<N, 0>::CHECK;
        out.clear();
    }

    /// Evaluates the alarms of this `/TcsFixedQueries/QueryStatusVersion`
    /// packet's values like `alarms()`, counting the earlier samples for change
    /// ranges, minViolations and minConformance.
    ///
    /// # Arguments
    ///
    /// * `m`   - The state of the alarms that depend on earlier samples, which
    ///           the method reads and updates.
    /// * `t`   - This sample's time, in seconds.
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn monitor<const N: usize>(
        &self,
        m: &mut AlarmMonitor,
        t: f64,
        out: &mut pk::Alarms<N>,
    ) {
        let () = pk::Room::<N, 0>::CHECK;
        out.clear();
    }

    /// The number of MathAlgorithms this packet triggers.
    pub const ALGORITHMS: usize = 0;

    /// Evaluates the MathAlgorithms that a
    /// `/TcsFixedQueries/QueryStatusVersion` packet triggers, from this one's
    /// values.
    ///
    /// # Returns
    ///
    /// The output of each, `None` when an input is absent or a custom
    /// algorithm's function isn't set or fails.
    pub fn algorithms(&self) -> pk::Outputs<0> {
        let mut o = pk::Outputs::new();
        o
    }

    /// The number of fields with a ValidityCondition.
    pub const VALIDITY: usize = 0;

    /// Evaluates the ValidityCondition of each of this
    /// `/TcsFixedQueries/QueryStatusVersion` packet's fields that has one.
    ///
    /// # Returns
    ///
    /// Whether each holds, `None` when the field or a value the condition reads
    /// is absent.
    pub fn validity(&self) -> pk::Validities<0> {
        let mut v = pk::Validities::new();
        v
    }
}

impl Packet for QueryStatusVersion {
    const NAME: &'static str = "/TcsFixedQueries/QueryStatusVersion";
    const MAX_BYTES: usize = 5;

    fn decode_prefix(data: &[u8]) -> Result<(Self, usize)> {
        let mut r = BitReader::new(data);
        let v9 = r.be(8, "Opcode")? as u8;
        let v10 = r.be(32, "Sequence")? as u32;
        if !((v9 as i128) == 6) {
            return Err(PacketError::Mismatch {
                container: "/TcsFixedQueries/QueryStatusVersion",
                criterion: "Opcode = 6",
            });
        }
        Ok((QueryStatusVersion { sequence: v10 }, r.used()))
    }

    fn encode_into(&self, w: &mut BitWriter<'_>) -> Result<()> {
        w.be(8, pk::from_unsigned(6 as u64, 8, "Opcode")?)?;
        w.be(32, pk::from_unsigned(self.sequence as u64, 32, "Sequence")?)?;
        Ok(())
    }
}

impl fmt::Display for QueryStatusVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QueryStatusVersion{")?;
        f.write_str("sequence=")?;
        write!(f, "{}", self.sequence)?;
        f.write_char('}')
    }
}

/// Every concrete packet derived from `/TcsFixedQueries/FixedQueryAnswer`.
#[derive(Debug, Clone, PartialEq)]
pub enum FixedQueryAnswerKind {
    QueryVersionAnswer(QueryVersionAnswer),
    QueryStatusVersionAnswer(QueryStatusVersionAnswer),
}

impl Packet for FixedQueryAnswerKind {
    const NAME: &'static str = "/TcsFixedQueries/FixedQueryAnswer";
    const MAX_BYTES: usize = 17;

    /// Decodes the root's entries, then picks the first child (in
    /// document order) whose criteria match, recursively.
    fn decode_prefix(data: &[u8]) -> Result<(Self, usize)> {
        let mut r = BitReader::new(data);
        let v1 = r.be(8, "Opcode")? as u8;
        let v2 = r.be(32, "Sequence")? as u32;
        let v3 = StatusType(r.be(8, "Status")? as i64);
        let v4 = r.be(64, "Timestamp")? as u64;
        if (v1 as i128) == 5 {
            let v5 = r.be(8, "Major")? as u8;
            let v6 = r.be(8, "Minor")? as u8;
            let v7 = r.be(8, "Patch")? as u8;
            return Ok((
                Self::QueryVersionAnswer(QueryVersionAnswer {
                    sequence: v2,
                    status: v3,
                    timestamp: v4,
                    major: v5,
                    minor: v6,
                    patch: v7,
                }),
                r.used(),
            ));
        }
        if (v1 as i128) == 6 {
            let v8 = r.be(16, "StatusVersion")? as u16;
            return Ok((
                Self::QueryStatusVersionAnswer(QueryStatusVersionAnswer {
                    sequence: v2,
                    status: v3,
                    timestamp: v4,
                    status_version: v8,
                }),
                r.used(),
            ));
        }
        return Err(PacketError::NoMatch {
            container: "/TcsFixedQueries/FixedQueryAnswer",
        });
    }

    fn encode_into(&self, w: &mut BitWriter<'_>) -> Result<()> {
        match self {
            Self::QueryVersionAnswer(p) => p.encode_into(w),
            Self::QueryStatusVersionAnswer(p) => p.encode_into(w),
        }
    }
}

impl fmt::Display for FixedQueryAnswerKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::QueryVersionAnswer(p) => p.fmt(f),
            Self::QueryStatusVersionAnswer(p) => p.fmt(f),
        }
    }
}

impl FixedQueryAnswerKind {
    /// The most alarms that a member gives.
    pub const ALARMS: usize = 0;

    /// Evaluates the alarms of the values of this packet derived from
    /// `/TcsFixedQueries/FixedQueryAnswer`, as its own `alarms()` does.
    ///
    /// # Arguments
    ///
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn alarms<const N: usize>(&self, out: &mut pk::Alarms<N>) {
        let () = pk::Room::<N, 0>::CHECK;
        match self {
            Self::QueryVersionAnswer(p) => p.alarms(out),
            Self::QueryStatusVersionAnswer(p) => p.alarms(out),
        }
    }

    /// The most MathAlgorithms that a member triggers.
    pub const ALGORITHMS: usize = 0;

    /// Evaluates the MathAlgorithms that this packet derived from
    /// `/TcsFixedQueries/FixedQueryAnswer` triggers, as its own `algorithms()`
    /// does.
    ///
    /// # Returns
    ///
    /// The output of each, `None` when it can't be computed.
    pub fn algorithms(&self) -> pk::Outputs<0> {
        let mut out = pk::Outputs::new();
        match self {
            Self::QueryVersionAnswer(p) => {
                for o in p.algorithms().as_slice() {
                    out.push(o.name, o.value);
                }
            }
            Self::QueryStatusVersionAnswer(p) => {
                for o in p.algorithms().as_slice() {
                    out.push(o.name, o.value);
                }
            }
        }
        out
    }

    /// The most fields with a ValidityCondition that a member has.
    pub const VALIDITY: usize = 0;

    /// Evaluates the ValidityConditions of the fields of this packet derived
    /// from `/TcsFixedQueries/FixedQueryAnswer`, as its own `validity()` does.
    ///
    /// # Returns
    ///
    /// Whether each holds, `None` when the field or a value the condition reads
    /// is absent.
    pub fn validity(&self) -> pk::Validities<0> {
        let mut out = pk::Validities::new();
        match self {
            Self::QueryVersionAnswer(p) => {
                for v in p.validity().as_slice() {
                    out.push(v.field, v.valid);
                }
            }
            Self::QueryStatusVersionAnswer(p) => {
                for v in p.validity().as_slice() {
                    out.push(v.field, v.valid);
                }
            }
        }
        out
    }

    /// Evaluates the alarms of the values of this packet derived from
    /// `/TcsFixedQueries/FixedQueryAnswer`, as its own `monitor()` does.
    ///
    /// # Arguments
    ///
    /// * `m`   - The state of the alarms that depend on earlier samples, which
    ///           the method reads and updates.
    /// * `t`   - This sample's time, in seconds.
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn monitor<const N: usize>(
        &self,
        m: &mut AlarmMonitor,
        t: f64,
        out: &mut pk::Alarms<N>,
    ) {
        let () = pk::Room::<N, 0>::CHECK;
        match self {
            Self::QueryVersionAnswer(p) => p.monitor(m, t, out),
            Self::QueryStatusVersionAnswer(p) => p.monitor(m, t, out),
        }
    }
}

impl From<QueryVersionAnswer> for FixedQueryAnswerKind {
    fn from(p: QueryVersionAnswer) -> Self {
        Self::QueryVersionAnswer(p)
    }
}

impl From<QueryStatusVersionAnswer> for FixedQueryAnswerKind {
    fn from(p: QueryStatusVersionAnswer) -> Self {
        Self::QueryStatusVersionAnswer(p)
    }
}

/// Every concrete packet derived from `/TcsFixedQueries/FixedQuery`.
#[derive(Debug, Clone, PartialEq)]
pub enum FixedQueryKind {
    QueryVersion(QueryVersion),
    QueryStatusVersion(QueryStatusVersion),
}

impl Packet for FixedQueryKind {
    const NAME: &'static str = "/TcsFixedQueries/FixedQuery";
    const MAX_BYTES: usize = 5;

    /// Decodes the root's entries, then picks the first child (in
    /// document order) whose criteria match, recursively.
    fn decode_prefix(data: &[u8]) -> Result<(Self, usize)> {
        let mut r = BitReader::new(data);
        let v9 = r.be(8, "Opcode")? as u8;
        let v10 = r.be(32, "Sequence")? as u32;
        if (v9 as i128) == 5 {
            return Ok((
                Self::QueryVersion(QueryVersion { sequence: v10 }),
                r.used(),
            ));
        }
        if (v9 as i128) == 6 {
            return Ok((
                Self::QueryStatusVersion(QueryStatusVersion { sequence: v10 }),
                r.used(),
            ));
        }
        return Err(PacketError::NoMatch {
            container: "/TcsFixedQueries/FixedQuery",
        });
    }

    fn encode_into(&self, w: &mut BitWriter<'_>) -> Result<()> {
        match self {
            Self::QueryVersion(p) => p.encode_into(w),
            Self::QueryStatusVersion(p) => p.encode_into(w),
        }
    }
}

impl fmt::Display for FixedQueryKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::QueryVersion(p) => p.fmt(f),
            Self::QueryStatusVersion(p) => p.fmt(f),
        }
    }
}

impl FixedQueryKind {
    /// The most alarms that a member gives.
    pub const ALARMS: usize = 0;

    /// Evaluates the alarms of the values of this packet derived from
    /// `/TcsFixedQueries/FixedQuery`, as its own `alarms()` does.
    ///
    /// # Arguments
    ///
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn alarms<const N: usize>(&self, out: &mut pk::Alarms<N>) {
        let () = pk::Room::<N, 0>::CHECK;
        match self {
            Self::QueryVersion(p) => p.alarms(out),
            Self::QueryStatusVersion(p) => p.alarms(out),
        }
    }

    /// The most MathAlgorithms that a member triggers.
    pub const ALGORITHMS: usize = 0;

    /// Evaluates the MathAlgorithms that this packet derived from
    /// `/TcsFixedQueries/FixedQuery` triggers, as its own `algorithms()` does.
    ///
    /// # Returns
    ///
    /// The output of each, `None` when it can't be computed.
    pub fn algorithms(&self) -> pk::Outputs<0> {
        let mut out = pk::Outputs::new();
        match self {
            Self::QueryVersion(p) => {
                for o in p.algorithms().as_slice() {
                    out.push(o.name, o.value);
                }
            }
            Self::QueryStatusVersion(p) => {
                for o in p.algorithms().as_slice() {
                    out.push(o.name, o.value);
                }
            }
        }
        out
    }

    /// The most fields with a ValidityCondition that a member has.
    pub const VALIDITY: usize = 0;

    /// Evaluates the ValidityConditions of the fields of this packet derived
    /// from `/TcsFixedQueries/FixedQuery`, as its own `validity()` does.
    ///
    /// # Returns
    ///
    /// Whether each holds, `None` when the field or a value the condition reads
    /// is absent.
    pub fn validity(&self) -> pk::Validities<0> {
        let mut out = pk::Validities::new();
        match self {
            Self::QueryVersion(p) => {
                for v in p.validity().as_slice() {
                    out.push(v.field, v.valid);
                }
            }
            Self::QueryStatusVersion(p) => {
                for v in p.validity().as_slice() {
                    out.push(v.field, v.valid);
                }
            }
        }
        out
    }

    /// Evaluates the alarms of the values of this packet derived from
    /// `/TcsFixedQueries/FixedQuery`, as its own `monitor()` does.
    ///
    /// # Arguments
    ///
    /// * `m`   - The state of the alarms that depend on earlier samples, which
    ///           the method reads and updates.
    /// * `t`   - This sample's time, in seconds.
    /// * `out` - Emptied, then given the alarms: room for at least `ALARMS`,
    ///           which compiling checks.
    pub fn monitor<const N: usize>(
        &self,
        m: &mut AlarmMonitor,
        t: f64,
        out: &mut pk::Alarms<N>,
    ) {
        let () = pk::Room::<N, 0>::CHECK;
        match self {
            Self::QueryVersion(p) => p.monitor(m, t, out),
            Self::QueryStatusVersion(p) => p.monitor(m, t, out),
        }
    }
}

impl From<QueryVersion> for FixedQueryKind {
    fn from(p: QueryVersion) -> Self {
        Self::QueryVersion(p)
    }
}

impl From<QueryStatusVersion> for FixedQueryKind {
    fn from(p: QueryStatusVersion) -> Self {
        Self::QueryStatusVersion(p)
    }
}

// Every type here can be sent to another thread and shared between threads.
const _: () = {
    tcsxtce::assert_send_sync::<StatusType>();
    tcsxtce::assert_send_sync::<AlarmMonitor>();
    tcsxtce::assert_send_sync::<QueryVersionAnswer>();
    tcsxtce::assert_send_sync::<QueryStatusVersionAnswer>();
    tcsxtce::assert_send_sync::<QueryVersion>();
    tcsxtce::assert_send_sync::<QueryStatusVersion>();
    tcsxtce::assert_send_sync::<FixedQueryAnswerKind>();
    tcsxtce::assert_send_sync::<FixedQueryKind>();
};
