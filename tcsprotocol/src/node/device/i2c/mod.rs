//! I2C groups: a bus, and the devices addressed on it.
//!
//! The kind of endpoint that is not located by a name alone. Every endpoint
//! of an I2C group opens the same bus device and is told apart by the address
//! the master sends to, which is why an I2C endpoint carries both and why the
//! addresses the specification reserves are refused here rather than at the
//! first transfer.
//!
//! There is no framing to configure: the protocol fixes it at eight data bits,
//! most significant first, followed by an acknowledge bit.

use tcsos::time::Duration;

use serde::Serialize;

use crate::endpoint_config::{
    bad, parse_u32, reject_foreign_fields, EndpointConfigResult, GroupKind,
    LinkTerms,
};
use crate::endpoint_config::{parse_flag, parse_timeout, reject_stream};

/// Attributes of an I2C group.
///
/// There is no byte length, parity, or stop bits here, because the protocol
/// fixes the framing of a byte: eight data bits, most significant first,
/// followed by an acknowledge bit. What is left to configure is how the
/// master addresses a device and how hard it tries to complete a transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct I2cParams {
    /// Address devices with ten address bits rather than seven.
    pub ten_bit: bool,
    /// Append an SMBus packet error check, a CRC-8, to each transfer.
    pub pec: bool,
    /// Times a transfer is retried after a lost arbitration or an
    /// unexpected NAK.
    pub retries: u32,
    /// How long a transfer waits before it fails, rounded up to the 10 ms
    /// the bus driver keeps it in.
    pub timeout: Option<Duration>,
}

impl I2cParams {
    /// Gives the timeout the bus driver will actually keep.
    ///
    /// The bus driver keeps a timeout in units of 10 ms, so a timeout that is
    /// not a whole number of them takes the next one up.
    ///
    /// # Returns
    ///
    /// The timeout rounded up to a whole number of 10 ms units, at least one,
    /// or `None` when no timeout is set.
    pub fn effective_timeout(&self) -> Option<Duration> {
        self.timeout.map(|t| {
            let units = t.as_millis().div_ceil(10).max(1);
            Duration::from_millis(units as u64 * 10)
        })
    }
}

/// Addresses the I2C specification keeps for itself, and so which cannot
/// name a device.
///
/// `0x00` to `0x07` carry the general call, the CBUS address, and the
/// high-speed master code; `0x78` to `0x7F` carry the 10-bit addressing
/// prefix and the block the specification reserves for future use. What is
/// left, `0x08` to `0x77`, is the 112 addresses a 7-bit bus really offers.
///
/// These apply to 7-bit addressing only. A 10-bit transfer is introduced by
/// the `0x78` prefix and then carries its address in the bytes that follow,
/// so the whole 10-bit space is available.
const I2C_RESERVED_LOW: std::ops::RangeInclusive<u32> = 0x00..=0x07;
const I2C_RESERVED_HIGH: std::ops::RangeInclusive<u32> = 0x78..=0x7F;

/// Parses an I2C slave address, in decimal or in hex with an `0x` prefix.
///
/// How wide an address may be follows from the group's addressing mode, so
/// a file that writes a 10-bit address in a 7-bit group is told which of the
/// two it got wrong.
///
/// # Arguments
///
/// * `group`   - The group's name, for the messages.
/// * `text`    - The address as the file wrote it.
/// * `ten_bit` - Whether the group addresses its devices with ten bits.
///
/// # Returns
///
/// The address.
///
/// # Errors
///
/// An address that is not a whole number, does not fit the group's width,
/// or, in a 7-bit group, is one the I2C specification reserves.
pub(crate) fn parse_i2c_address(
    group: &str,
    text: &str,
    ten_bit: bool,
) -> EndpointConfigResult<u16> {
    let text = text.trim();
    // The one grammar every integer in these files is written in: decimal, or
    // hexadecimal with an `0x` prefix, underscores allowed among the digits.
    // An address is the field that wants the hexadecimal most -- a datasheet
    // says 0x48 and never 72 -- and the same spelling works everywhere else.
    let value = crate::whole::whole_u32(text)
        .map_err(|why| bad(group, &format!("address: {why}")))?;

    let (limit, width) = if ten_bit { (0x3FF, 10) } else { (0x7F, 7) };
    if value > limit {
        // Worth suggesting the wider mode only to a group that is not
        // already in it.
        let hint = if ten_bit {
            ""
        } else {
            ". A group addressing its devices with ten bits says ten_bit: true"
        };
        return Err(bad(
            group,
            &format!(
                "address {text} does not fit in {width} bits: expected 0 to \
                 {limit:#X}{hint}"
            ),
        ));
    }

    // A reserved address is in range and still cannot name a device, so it is
    // worth catching here rather than as a silent failure to answer on a bus.
    if !ten_bit
        && (I2C_RESERVED_LOW.contains(&value)
            || I2C_RESERVED_HIGH.contains(&value))
    {
        return Err(bad(
            group,
            &format!(
                "address {text} is reserved by the I2C specification and \
                 cannot name a device: {:#04X} to {:#04X} and {:#04X} to \
                 {:#04X} are reserved, leaving {:#04X} to {:#04X} for devices",
                I2C_RESERVED_LOW.start(),
                I2C_RESERVED_LOW.end(),
                I2C_RESERVED_HIGH.start(),
                I2C_RESERVED_HIGH.end(),
                I2C_RESERVED_LOW.end() + 1,
                I2C_RESERVED_HIGH.start() - 1,
            ),
        ));
    }

    Ok(value as u16)
}

/// Reads what an I2C group says, and what it must say.
///
/// Nothing is required: a bus with no attributes stated is a 7-bit bus with
/// no packet error check, no retries, and whatever rate the platform has it
/// at. There is no stream section, because a transfer on a bus is delimited
/// by the transfer itself rather than by anything in the data.
///
/// # Arguments
///
/// * `name` - The group's name, for the messages.
/// * `g`    - The group's terms as the file states them.
///
/// # Returns
///
/// The bus's addressing mode, packet error check, retries and timeout.
///
/// # Errors
///
/// A term that does not belong to I2C, a `stream`, a flag that is not a
/// boolean, and `retries` or `timeout` that does not read.
pub(crate) fn group_kind_of(
    name: &str,
    g: LinkTerms,
) -> EndpointConfigResult<GroupKind> {
    group_kind_named(name, "i2c", g)
}

/// Settles an I2C bus's terms for a type that is reached as `i2c` is, naming
/// that type in a complaint: see [`super::i2c_tmass`].
///
/// # Arguments
///
/// * `name`      - The group's name, for the messages.
/// * `node_type` - The type the file wrote, for the messages.
/// * `g`         - The group's terms as the file states them.
///
/// # Returns
///
/// The bus's terms, as [`group_kind_of`] gives them.
///
/// # Errors
///
/// What [`group_kind_of`] refuses.
pub(crate) fn group_kind_named(
    name: &str,
    node_type: &'static str,
    g: LinkTerms,
) -> EndpointConfigResult<GroupKind> {
    reject_foreign_fields(
        name,
        node_type,
        &g,
        &["ten_bit", "pec", "retries", "timeout"],
    )?;
    reject_stream(name, node_type, g.stream.is_some())?;

    let ten_bit =
        parse_flag(name, "ten_bit", g.ten_bit.as_ref())?.unwrap_or(false);
    let pec = parse_flag(name, "pec", g.pec.as_ref())?.unwrap_or(false);

    let retries = match g.retries.as_ref() {
        Some(s) => parse_u32(name, "retries", s)?,
        None => 0,
    };

    let timeout = match g.timeout.as_ref() {
        Some(s) => parse_timeout(name, s)?,
        None => None,
    };

    Ok(GroupKind::I2c(I2cParams {
        ten_bit,
        pec,
        retries,
        timeout,
    }))
}

/// The most bytes one register is: what one I2C block transfer carries,
/// as `tcsos::linux::i2c::BLOCK_MAX` is, which is Linux's alone.
pub const REGISTER_BYTES_MAX: u8 = 32;

/// One entry of a register list, as a node holds it, read: see
/// `crate::graph::RECORDS`.
///
/// # Arguments
///
/// * `what`  - The node's name, for the messages.
/// * `list`  - The list, `setup` or `reads`, for the messages.
/// * `entry` - The entry, `register=0x00 bytes=2 value=0x4127`.
///
/// # Returns
///
/// The register, its size, and its value as written, if it gives one.
///
/// # Errors
///
/// A message naming the node and the list for a register that is not 0x00
/// to 0xFF, or a size that is not 1 to 32.
fn entry_of<'e>(
    what: &str,
    list: &str,
    entry: &'e str,
) -> Result<(u8, u8, Option<&'e str>), String> {
    let fields = crate::graph::record_fields(entry);
    let field = |name: &str| {
        fields
            .iter()
            .find(|(f, _)| *f == name)
            .map(|(_, value)| *value)
    };
    let register = field("register").unwrap_or_default();
    let register = crate::whole::whole_u8(register).map_err(|_| {
        format!(
            "\"{what}\": {list} names register {register}, and a register \
             is a number from 0x00 to 0xFF"
        )
    })?;
    let bytes = field("bytes").unwrap_or_default();
    let bytes = crate::whole::whole_u8(bytes)
        .ok()
        .filter(|b| (1..=REGISTER_BYTES_MAX).contains(b))
        .ok_or_else(|| {
            format!(
                "\"{what}\": {list}'s register {register:#04X} is {bytes} \
                 bytes, and a register is 1 to {REGISTER_BYTES_MAX} bytes, \
                 the most one I2C block transfer carries"
            )
        })?;
    Ok((register, bytes, field("value")))
}

/// A register's value, as written, in the order the chip takes it: most
/// significant byte first, as a number is written.
///
/// # Arguments
///
/// * `what`     - The node's name, for the messages.
/// * `register` - The register, for the messages.
/// * `bytes`    - Its size.
/// * `text`     - The value, decimal or `0x` hexadecimal; a hexadecimal one
///                may be as long as the register.
///
/// # Returns
///
/// Its bytes, `bytes` of them.
///
/// # Errors
///
/// A message naming the node and the register for a value that is not a
/// number, or does not fit in `bytes`.
fn value_of(
    what: &str,
    register: u8,
    bytes: u8,
    text: &str,
) -> Result<Vec<u8>, String> {
    let too_big = || {
        format!(
            "\"{what}\": setup writes {text} to register {register:#04X}, \
             which does not fit in its {bytes} bytes"
        )
    };
    let size = usize::from(bytes);
    let hex = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
    let mut value = vec![0u8; size];
    match hex {
        // Digit by digit, so a value as long as a block is written as one.
        Some(digits) => {
            let digits: Vec<u32> = digits
                .chars()
                .filter(|c| *c != '_')
                .map(|c| c.to_digit(16))
                .collect::<Option<_>>()
                .filter(|d: &Vec<u32>| !d.is_empty())
                .ok_or_else(|| {
                    format!(
                        "\"{what}\": setup's value {text} for register \
                         {register:#04X} is not a number in hexadecimal"
                    )
                })?;
            let significant: Vec<u32> =
                digits.into_iter().skip_while(|d| *d == 0).collect();
            if significant.len() > size * 2 {
                return Err(too_big());
            }
            for (at, digit) in significant.iter().rev().enumerate() {
                value[size - 1 - at / 2] |= (*digit as u8) << (4 * (at % 2));
            }
        }
        None => {
            let number = crate::whole::whole(text).map_err(|why| {
                format!(
                    "\"{what}\": setup's value for register {register:#04X}: \
                     {why}"
                )
            })?;
            let all = number.to_be_bytes();
            let used = all.iter().skip_while(|b| **b == 0).count();
            if used > size {
                return Err(too_big());
            }
            value[size - used..].copy_from_slice(&all[all.len() - used..]);
        }
    }
    Ok(value)
}

/// Says a register named twice in one list, which is a mistake rather than
/// a design: a reading that reads one register twice, or a setup that
/// writes one twice.
///
/// # Arguments
///
/// * `what`      - The node's name, for the message.
/// * `list`      - The list, for the message.
/// * `registers` - Its registers, in order.
///
/// # Errors
///
/// A message naming the node, the list and the register.
fn once_each(
    what: &str,
    list: &str,
    registers: impl Iterator<Item = u8>,
) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for register in registers {
        if !seen.insert(register) {
            return Err(format!(
                "\"{what}\": {list} names register {register:#04X} twice: \
                 name it once"
            ));
        }
    }
    Ok(())
}

/// A register-mapped device's `reads`, as a node holds them, read.
///
/// # Arguments
///
/// * `what`   - The node's name, for the messages.
/// * `joined` - The list, its entries joined: see `crate::graph::RECORDS`.
///
/// # Returns
///
/// Each register read for a reading, in order.
///
/// # Errors
///
/// A message naming the node for a register or a size out of range, or a
/// register named twice.
pub(crate) fn reads_of(
    what: &str,
    joined: &str,
) -> Result<Vec<crate::types::RegisterRead>, String> {
    let reads = crate::graph::entries(joined)
        .into_iter()
        .map(|entry| {
            entry_of(what, "reads", entry).map(|(register, bytes, _)| {
                crate::types::RegisterRead { register, bytes }
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    once_each(what, "reads", reads.iter().map(|read| read.register))?;
    Ok(reads)
}

/// A register-mapped device's `setup`, as a node holds it, read.
///
/// # Arguments
///
/// * `what`   - The node's name, for the messages.
/// * `joined` - The list, its entries joined: see `crate::graph::RECORDS`.
///
/// # Returns
///
/// Each register written when the device is opened, in order.
///
/// # Errors
///
/// A message naming the node for a register or a size out of range, a
/// value that does not fit its size, or a register named twice.
pub(crate) fn setup_of(
    what: &str,
    joined: &str,
) -> Result<Vec<crate::types::RegisterWrite>, String> {
    let setup = crate::graph::entries(joined)
        .into_iter()
        .map(|entry| {
            let (register, bytes, value) = entry_of(what, "setup", entry)?;
            let value =
                value_of(what, register, bytes, value.unwrap_or_default())?;
            Ok(crate::types::RegisterWrite { register, value })
        })
        .collect::<Result<Vec<_>, String>>()?;
    once_each(what, "setup", setup.iter().map(|write| write.register))?;
    Ok(setup)
}

/// The name the kernel's `i2c-stub` gives the adapter it makes, which is how
/// a dummy bus is told from a real one, and how tcs-sim finds the bus it
/// simulates on. tcs-helpers' `bin/mki2c` keeps a copy, being a shell
/// script, which a test in tcs-sim holds to this.
pub const STUB_ADAPTER: &str = "SMBus stub driver";

/// What a simulated run asks to change on an I2C node that is a real device.
const TO_SIMULATE: &str =
    "point path at the i2c-stub bus, which tcs-helpers' bin/mki2c makes";

/// Judges whether a bus is the kernel's `i2c-stub`, from the name of the
/// adapter behind it. See [`crate::simulate`].
///
/// By the adapter's name and not the bus number, which is given out as
/// adapters appear: `/dev/i2c-7` is the stub on one host and a display's
/// gmbus on the next.
///
/// # Arguments
///
/// * `host` - The host, whose `/sys` is read.
/// * `bus`  - The bus's device path, such as `/dev/i2c-1`.
///
/// # Returns
///
/// The judgement, with what to change if it is a real device.
pub fn judged(
    host: &crate::simulate::Host,
    bus: &str,
) -> crate::simulate::Judged {
    match host.device_of(bus) {
        Ok(device) => adapter_judged(bus, &device),
        Err(found) => found.judged("path", TO_SIMULATE),
    }
}

/// Judges a bus by its adapter's name.
///
/// # Arguments
///
/// * `bus`    - The bus's device path, for the messages.
/// * `device` - Its kernel directory: an i2c-dev class device, whose `name`
///              is its adapter's.
///
/// # Returns
///
/// A dummy device for the i2c-stub's adapter, hardware for any other name, and
/// cannot-tell when there is no name.
fn adapter_judged(
    bus: &str,
    device: &std::path::Path,
) -> crate::simulate::Judged {
    use crate::simulate::{read_line, Judged};
    match read_line(&device.join("name")) {
        Some(name) if name == STUB_ADAPTER => Judged::dummy(
            format!("{bus} is the i2c-stub's adapter"),
            "path",
            TO_SIMULATE,
        ),
        Some(name) => Judged::hardware(
            format!("{bus} is a real adapter ({name})"),
            "path",
            TO_SIMULATE,
        ),
        None => Judged::cannot_tell(
            format!("{bus}'s adapter has no name in {}", device.display()),
            "path",
            TO_SIMULATE,
        ),
    }
}

#[cfg(test)]
mod judged_tests {
    use super::*;
    use crate::simulate::Verdict;

    /// Makes a directory that looks like an adapter's kernel directory.
    ///
    /// # Arguments
    ///
    /// * `name` - The adapter's name, or `None` for a directory with no
    ///            `name` file.
    ///
    /// # Returns
    ///
    /// The directory, removed when dropped.
    ///
    /// # Panics
    ///
    /// If the directory or its file cannot be made.
    fn adapter(name: Option<&str>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        if let Some(name) = name {
            tcsos::fs::write(dir.path().join("name"), format!("{name}\n"))
                .unwrap();
        }
        dir
    }

    #[test]
    fn the_stub_is_a_dummy_and_a_real_adapter_is_named() {
        let stub = adapter(Some(STUB_ADAPTER));
        assert_eq!(
            adapter_judged("/dev/i2c-7", stub.path()).verdict,
            Verdict::Dummy
        );

        let real = adapter(Some("i915 gmbus dpb"));
        let judged = adapter_judged("/dev/i2c-1", real.path());
        assert_eq!(judged.verdict, Verdict::Hardware);
        assert_eq!(
            judged.found,
            "/dev/i2c-1 is a real adapter (i915 gmbus dpb)"
        );

        let nameless = adapter(None);
        assert_eq!(
            adapter_judged("/dev/i2c-2", nameless.path()).verdict,
            Verdict::CannotTell
        );
    }

    #[test]
    fn a_bus_with_nothing_at_it_cannot_be_told() {
        let judged =
            judged(&crate::simulate::Host::this(), "/nonexistent/i2c-99");
        assert_eq!(judged.verdict, Verdict::Absent);
        assert_eq!(judged.found, "nothing is at /nonexistent/i2c-99");
    }
}
