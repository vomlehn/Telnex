//! A bluetooth device: one value of a Bluetooth Low Energy sensor, read,
//! notified and written through the attribute protocol (ATT) over the
//! kernel's Bluetooth sockets, with no daemon.
//!
//! A sensor that speaks Bluetooth LE holds its data in characteristics,
//! each in a service and each named by a UUID: a thermometer's Health
//! Thermometer service (`1809`) holds its Temperature Measurement
//! (`2a1c`). A `bluetooth` node reaches one characteristic's value: read
//! at its `polling_interval`, or taken as the sensor notifies it, with
//! `notify: true`; and what reaches its `moc-in` is written to it. See
//! "Bluetooth Devices: a Sensor's Characteristic" in
//! `docs/tcspecial-design.rst`.
//!
//! The words are the Bluetooth Core Specification's (Volume 3, Parts F and
//! G). tcspecial is the GATT client, the sensor the GATT server. "Attribute"
//! in ATT means an item the sensor holds, not a node's attribute; the docs
//! say "ATT attribute" for it.
//!
//! The sensor is found by the adapter it is reached through, its device
//! address and the type of that address -- public or random, which an LE
//! connection must be told and which the address does not show. Nothing
//! pairs yet: a characteristic the sensor gives only over an encrypted link
//! is refused, saying so.
//!
//! GATT lets a sensor hold two services with one UUID, and a service two
//! characteristics with one. A configuration naming such a value does not
//! say which is meant: `duplicate_uuid` says what is done, `refuse` by
//! default, or `first`, the lowest handle, as Android's
//! `BluetoothGatt.getService(UUID)` takes. Python's bleak refuses, as the
//! default here does.

use serde::{Deserialize, Serialize};

use crate::endpoint_config::{
    bad, parse_flag, reject_foreign_fields, reject_stream, require,
    EndpointConfigResult, GroupKind, LinkTerms,
};

/// The attributes that locate a bluetooth device, in the order its section
/// of the design gives them.
pub const LOCATORS: [&str; 3] = ["adapter", "address", "address_type"];

/// The terms a bluetooth device gives besides those that locate it: the
/// value it reaches, and how.
pub const TERMS: [&str; 4] =
    ["service", "characteristic", "notify", "duplicate_uuid"];

/// What is done where a UUID names more than one service or characteristic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Duplicates {
    /// Refused, naming the handles found: the default.
    Refuse,
    /// The one with the lowest handle taken.
    First,
}

/// A bluetooth device's link terms: the value it reaches, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothParams {
    /// The service's UUID, most significant byte first.
    pub service: [u8; 16],
    /// The characteristic's UUID, most significant byte first.
    pub characteristic: [u8; 16],
    /// Whether its value is taken as the sensor notifies it, rather than
    /// read.
    pub notify: bool,
    /// What is done where either UUID names more than one.
    pub duplicates: Duplicates,
}

/// The Bluetooth Base UUID, 00000000-0000-1000-8000-00805F9B34FB, most
/// significant byte first: a 16-bit UUID is this with its bytes third and
/// fourth.
const BASE: [u8; 16] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80,
    0x5f, 0x9b, 0x34, 0xfb,
];

/// Reads a UUID as a configuration writes it: four hexadecimal digits for
/// a 16-bit UUID the Bluetooth SIG assigned, such as `2a1c`, or the
/// 8-4-4-4-12 form, such as `6e400001-b5a3-f393-e0a9-e50e24dcca9e`.
///
/// # Arguments
///
/// * `what`      - The node's name, for the message.
/// * `attribute` - The attribute's name, for the message.
/// * `text`      - The UUID.
///
/// # Returns
///
/// The UUID, 128 bits, most significant byte first.
///
/// # Errors
///
/// A message naming the attribute for anything else: no `0x`, no braces,
/// no spaces, no other length.
pub fn uuid_of(
    what: &str,
    attribute: &str,
    text: &str,
) -> Result<[u8; 16], String> {
    let refused = || {
        format!(
            "\"{what}\": {attribute} is \"{text}\", which is not a UUID: \
             give four hexadecimal digits for one the Bluetooth SIG \
             assigned, such as 2a1c, or all 128 bits as \
             6e400001-b5a3-f393-e0a9-e50e24dcca9e"
        )
    };
    let hex = |s: &str| -> Option<Vec<u8>> {
        if !s.len().is_multiple_of(2)
            || !s.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
            .collect()
    };
    if text.len() == 4 {
        let short = hex(text).ok_or_else(refused)?;
        let mut whole = BASE;
        whole[2] = short[0];
        whole[3] = short[1];
        return Ok(whole);
    }
    let groups: Vec<&str> = text.split('-').collect();
    let lengths: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    if lengths != [8, 4, 4, 4, 12] {
        return Err(refused());
    }
    let bytes = hex(&groups.concat()).ok_or_else(refused)?;
    let mut whole = [0u8; 16];
    whole.copy_from_slice(&bytes);
    Ok(whole)
}

/// Writes a UUID as a message names it: four digits for one on the Base
/// UUID, and the 8-4-4-4-12 form otherwise.
///
/// # Arguments
///
/// * `uuid` - The UUID, most significant byte first.
///
/// # Returns
///
/// It, in lower case.
pub fn uuid_written(uuid: &[u8; 16]) -> String {
    let mut base = *uuid;
    base[2] = 0;
    base[3] = 0;
    if base == BASE {
        return format!("{:02x}{:02x}", uuid[2], uuid[3]);
    }
    let hex: String = uuid.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// What a bluetooth device says about its link: the value it reaches.
///
/// # Arguments
///
/// * `name` - The node's name, for the messages.
/// * `g`    - The link terms the node gave.
///
/// # Returns
///
/// The group kind.
///
/// # Errors
///
/// A term that is another type's, a `stream`, a service or characteristic
/// missing or not a UUID, a `notify` not `true` or `false`, and a
/// `duplicate_uuid` not `refuse` or `first`.
pub(crate) fn group_kind_of(
    name: &str,
    g: LinkTerms,
) -> EndpointConfigResult<GroupKind> {
    reject_foreign_fields(name, "bluetooth", &g, &TERMS)?;
    // A read is one value, whole, so nothing says where one ends.
    reject_stream(name, "bluetooth", g.stream.is_some())?;
    let uuid = |field: &'static str,
                given: Option<&crate::endpoint_config::Scalar>| {
        let given = require(name, "bluetooth", field, given)?;
        uuid_of(name, field, given.as_str()).map_err(|why| bad(name, &why))
    };
    let service = uuid("service", g.service.as_ref())?;
    let characteristic = uuid("characteristic", g.characteristic.as_ref())?;
    let notify =
        parse_flag(name, "notify", g.notify.as_ref())?.unwrap_or(false);
    let duplicates = match g.duplicate_uuid.as_ref().map(|s| s.as_str()) {
        None | Some("refuse") => Duplicates::Refuse,
        Some("first") => Duplicates::First,
        Some(other) => {
            return Err(bad(
                name,
                &format!(
                    "duplicate_uuid is \"{other}\": give refuse, to have a \
                     UUID that names more than one refused, or first, to \
                     take the one with the lowest handle"
                ),
            ))
        }
    };
    Ok(GroupKind::Bluetooth(BluetoothParams {
        service,
        characteristic,
        notify,
        duplicates,
    }))
}

/// Reads an adapter's name: `hci` and its number, as the kernel names it
/// and `bluetoothctl list` and `hciconfig` show it.
///
/// # Arguments
///
/// * `what`  - The node's name, for the message.
/// * `text`  - The name.
///
/// # Returns
///
/// It.
///
/// # Errors
///
/// A message for any other form.
pub fn adapter_of(what: &str, text: &str) -> Result<String, String> {
    let digits = text.strip_prefix("hci").unwrap_or("");
    let numbered = !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (digits.len() == 1 || !digits.starts_with('0'));
    if numbered {
        Ok(text.to_string())
    } else {
        Err(format!(
            "\"{what}\": adapter is \"{text}\", which is not an adapter's \
             name: give it as the kernel names it, such as hci0, which \
             `bluetoothctl list` shows"
        ))
    }
}

/// Reads a device address: six pairs of hexadecimal digits with colons
/// between, `AA:BB:CC:DD:EE:FF`, most significant first, as
/// `bluetoothctl` shows it.
///
/// # Arguments
///
/// * `what` - The node's name, for the message.
/// * `text` - The address.
///
/// # Returns
///
/// It, most significant byte first.
///
/// # Errors
///
/// A message for any other form.
pub fn address_of(what: &str, text: &str) -> Result<[u8; 6], String> {
    let refused = || {
        format!(
            "\"{what}\": address is \"{text}\", which is not a Bluetooth \
             device address: give six pairs of hexadecimal digits with \
             colons between, such as C4:7C:8D:6A:3E:91, as `bluetoothctl \
             devices` shows it"
        )
    };
    let pairs: Vec<&str> = text.split(':').collect();
    if pairs.len() != 6 {
        return Err(refused());
    }
    let mut address = [0u8; 6];
    for (to, pair) in address.iter_mut().zip(pairs) {
        if pair.len() != 2 || !pair.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(refused());
        }
        *to = u8::from_str_radix(pair, 16).map_err(|_| refused())?;
    }
    Ok(address)
}

/// Reads an address's type: `public` or `random`.
///
/// # Arguments
///
/// * `what` - The node's name, for the message.
/// * `text` - The type.
///
/// # Returns
///
/// True for a random address.
///
/// # Errors
///
/// A message for anything else.
pub fn random_of(what: &str, text: &str) -> Result<bool, String> {
    match text {
        "public" => Ok(false),
        "random" => Ok(true),
        other => Err(format!(
            "\"{what}\": address_type is \"{other}\": give public for an \
             address the maker registered, or random for one the sensor \
             made itself; `btmgmt find` shows which, as \"type LE Public\" \
             or \"type LE Random\""
        )),
    }
}

/// Whether a node's device puts data on its interface by itself: one that
/// notifies does, and one that is read does not.
///
/// # Arguments
///
/// * `node` - The node.
///
/// # Returns
///
/// True where it gives `notify: true`.
pub fn notifies(node: &crate::graph::Node) -> bool {
    node.attributes
        .get("notify")
        .is_some_and(|value| value.as_str().eq_ignore_ascii_case("true"))
}

/// A sensor's value as a message names it.
///
/// # Arguments
///
/// * `bt` - The device.
///
/// # Returns
///
/// Its characteristic, service, address and adapter.
pub fn named(bt: &crate::types::BluetoothConfig) -> String {
    let address: Vec<String> =
        bt.address.iter().map(|b| format!("{b:02X}")).collect();
    format!(
        "characteristic {} of service {} on {} ({}) through {}",
        uuid_written(&bt.characteristic),
        uuid_written(&bt.service),
        address.join(":"),
        if bt.random { "random" } else { "public" },
        bt.adapter
    )
}

/// What a simulated run asks to change on a bluetooth node.
const TO_SIMULATE: &str =
    "give a sim_address for tcs-sim to send its readings to: there is no \
     dummy Bluetooth sensor yet";

/// Judges a Bluetooth sensor: always a real one, there being no dummy yet.
/// See [`crate::simulate`].
///
/// # Arguments
///
/// * `bt` - The device.
///
/// # Returns
///
/// The judgement, with what to change.
pub fn judged(bt: &crate::types::BluetoothConfig) -> crate::simulate::Judged {
    crate::simulate::Judged::hardware(
        format!("Bluetooth sensor {} is a real one", named(bt)),
        "address",
        TO_SIMULATE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A UUID is four digits or the whole 128 bits, and nothing else.
    #[test]
    fn a_uuid_is_read_in_its_two_forms_only() {
        let short = uuid_of("t", "service", "2A1c").expect("short");
        assert_eq!(uuid_written(&short), "2a1c");
        let long = "6e400001-b5a3-f393-e0a9-e50e24dcca9e";
        assert_eq!(
            uuid_written(&uuid_of("t", "service", long).expect("long")),
            long
        );
        // The 128-bit spelling of a 16-bit UUID is that UUID.
        assert_eq!(
            uuid_of("t", "s", "00002a1c-0000-1000-8000-00805f9b34fb"),
            Ok(short)
        );
        for bad in [
            "",
            "2a1",
            "0x2a1c",
            "2a1c ",
            " 2a1c",
            "2a1g",
            "{6e400001-b5a3-f393-e0a9-e50e24dcca9e}",
            "6e400001b5a3f393e0a9e50e24dcca9e",
            "6e400001-b5a3-f393-e0a9-e50e24dcca9",
            "12345678",
        ] {
            let said = uuid_of("t", "service", bad).expect_err(bad);
            assert!(said.contains("not a UUID"), "{bad:?}: {said}");
        }
    }

    /// An address is six colon-separated pairs, and nothing else.
    #[test]
    fn an_address_is_six_pairs() {
        assert_eq!(
            address_of("t", "c4:7C:8D:6A:3E:91"),
            Ok([0xc4, 0x7c, 0x8d, 0x6a, 0x3e, 0x91])
        );
        for bad in [
            "C4:7C:8D:6A:3E",
            "C4:7C:8D:6A:3E:91:00",
            "C4-7C-8D-6A-3E-91",
            "C47C8D6A3E91",
            "C4:7C:8D:6A:3E:9",
            "C4:7C:8D:6A:3E:9G",
            " C4:7C:8D:6A:3E:91",
            "+4:7C:8D:6A:3E:91",
        ] {
            assert!(address_of("t", bad).is_err(), "{bad:?}");
        }
    }

    /// An adapter is hci and its number, written as the kernel writes it.
    #[test]
    fn an_adapter_is_hci_and_its_number() {
        assert_eq!(adapter_of("t", "hci0"), Ok("hci0".to_string()));
        assert_eq!(adapter_of("t", "hci10"), Ok("hci10".to_string()));
        for bad in ["hci", "hci01", "HCI0", "hci0 ", "bluetooth0", "0"] {
            assert!(adapter_of("t", bad).is_err(), "{bad:?}");
        }
        assert_eq!(random_of("t", "random"), Ok(true));
        assert_eq!(random_of("t", "public"), Ok(false));
        assert!(random_of("t", "Public").is_err());
    }

    /// A name says the characteristic, the service, the sensor and the
    /// adapter.
    #[test]
    fn a_sensor_is_named_in_full() {
        let bt = crate::types::BluetoothConfig {
            adapter: "hci0".to_string(),
            address: [0xc4, 0x7c, 0x8d, 0x6a, 0x3e, 0x91],
            random: true,
            service: uuid_of("t", "s", "1809").expect("uuid"),
            characteristic: uuid_of("t", "c", "2a1c").expect("uuid"),
            notify: false,
            duplicates: Duplicates::Refuse,
            read: true,
            write: false,
        };
        assert_eq!(
            named(&bt),
            "characteristic 2a1c of service 1809 on C4:7C:8D:6A:3E:91 \
             (random) through hci0"
        );
    }
}
