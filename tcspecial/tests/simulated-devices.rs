//! tcspecial flown against simulated devices of the types whose far end is a
//! device the kernel makes: what tcs-sim is to a node that gives a
//! `sim_address`, a socket on the loopback interface, which the test plays
//! itself. Each type here is also flown against the kernel's dummy device for
//! it by `kernel-dummies.rs`; this is the other half, the path a run on a
//! desk takes, and it needs no root, so a plain `cargo test` runs it.
//!
//! Each test flies an example -- `examples/iio` or `examples/i2c` -- with its
//! sockets moved to ports nothing holds and its device given a
//! `sim_address` (the IIO example's sensor made a joystick, an `evdev`
//! node, a clock, a `phc` node, a camera, a `v4l2` node, or a USB device,
//! a `usb` node, for those types, which have no example of their own), and
//! checks that
//! what the simulated device sends reaches the ground.

use tcsos::net::{SocketAddr, UdpSocket};

mod common;

use common::flown::{
    as_a_bluetooth_sensor, as_a_camera, as_a_clock, as_a_joystick,
    as_a_usb_device, heard_while, uncounted, Flown,
};

/// A socket that plays tcs-sim, and the address it sends to: the
/// `sim_address` a device that speaks first is reached at, which tcspecial
/// binds.
///
/// # Returns
///
/// The socket and the address, a port found free on the loopback interface.
fn tcs_sim() -> (UdpSocket, SocketAddr) {
    let socket = common::bound();
    let at = format!("127.0.0.1:{}", common::free())
        .parse()
        .expect("an address");
    (socket, at)
}

/// A simulated IIO sensor's sample sets reach the ground as they are sent:
/// a desk's run reads the sensor over UDP at its `sim_address`, and nothing
/// of the buffer the kernel would have is wanted.
#[test]
fn an_iio_device_is_flown_at_its_sim_address() {
    let (tcs_sim, at) = tcs_sim();
    let path = "path: \"/dev/iio:device1\"";
    let given = format!("{path}\n                sim_address: \"{at}\"");
    let flown = Flown::fly("iio", 40, (path, &given, 1));
    let ground = flown.ground_of("sensor");

    // One sample set of the example's read_size, sixteen bytes.
    let set: Vec<u8> = (0x10..0x20).collect();
    let heard = heard_while(
        &ground,
        || {
            tcs_sim.send_to(&set, at).expect("sent");
        },
        |datum| !datum.is_empty(),
    );
    assert_eq!(uncounted(&heard), set.as_slice());
}

/// A simulated joystick's axes reach the ground as tcs-sim sends them, four
/// bytes an axis, most significant first: a desk's run reads it over UDP at
/// its `sim_address`, which tcspecial binds, tcs-sim speaking first.
#[test]
fn an_evdev_device_is_flown_at_its_sim_address() {
    let (tcs_sim, at) = tcs_sim();
    let (sensor, joystick) = as_a_joystick(&format!(
        "path: \"/dev/input/event0\"\n                sim_address: \"{at}\""
    ));
    let flown = Flown::fly("iio", 40, (&sensor, &joystick, 1));
    let ground = flown.ground_of("sensor");

    // X at -100, the stick hard over, and Y at 37.
    let axes: Vec<u8> = [(-100i32).to_be_bytes(), 37i32.to_be_bytes()].concat();
    let heard = heard_while(
        &ground,
        || {
            tcs_sim.send_to(&axes, at).expect("sent");
        },
        |datum| !datum.is_empty(),
    );
    assert_eq!(uncounted(&heard), axes.as_slice());
}

/// A simulated PTP clock's readings reach the ground as tcs-sim sends them,
/// its time and its offset, eight bytes each, most significant first: a
/// desk's run reads it over UDP at its `sim_address`, which tcspecial
/// binds, tcs-sim speaking first.
#[test]
fn a_phc_device_is_flown_at_its_sim_address() {
    let (tcs_sim, at) = tcs_sim();
    let (sensor, clock) = as_a_clock(&format!(
        "path: \"/dev/ptp0\"\n                sim_address: \"{at}\""
    ));
    let flown = Flown::fly("iio", 40, (&sensor, &clock, 1));
    let ground = flown.ground_of("sensor");

    // A clock 37 seconds ahead of the system's, as TAI is of UTC.
    let reading: Vec<u8> = [
        1_800_000_037_000_000_000i64.to_be_bytes(),
        37_000_000_000i64.to_be_bytes(),
    ]
    .concat();
    let heard = heard_while(
        &ground,
        || {
            tcs_sim.send_to(&reading, at).expect("sent");
        },
        |datum| !datum.is_empty(),
    );
    assert_eq!(uncounted(&heard), reading.as_slice());
}

/// A simulated camera's frames reach the ground as tcs-sim sends them,
/// whole: a desk's run reads it over UDP at its `sim_address`, which
/// tcspecial binds, tcs-sim speaking first. A 160 by 120 grey frame is
/// 19200 bytes, far more than any other device's reading, which is what
/// is checked: that a frame is carried as one datum, all of it.
#[test]
fn a_v4l2_device_is_flown_at_its_sim_address() {
    let (tcs_sim, at) = tcs_sim();
    let (sensor, camera) = as_a_camera(&format!(
        "path: \"/dev/video0\"\n                sim_address: \"{at}\""
    ));
    let flown = Flown::fly("iio", 40, (&sensor, &camera, 1));
    let ground = flown.ground_of("sensor");

    // A ramp, each line a shade lighter than the one above it.
    let frame: Vec<u8> = (0..120u8)
        .flat_map(|line| std::iter::repeat_n(line * 2, 160))
        .collect();
    assert_eq!(frame.len(), 19_200);
    let heard = heard_while(
        &ground,
        || {
            tcs_sim.send_to(&frame, at).expect("sent");
        },
        |datum| !datum.is_empty(),
    );
    assert_eq!(uncounted(&heard), frame.as_slice());
}

/// A simulated temperature sensor on a thermal mass is read at its
/// `sim_address`, and what it reads reaches the ground converted, as the
/// example says, to micro-kelvin: tcs-sim's answer is the sensor's own
/// encoding, two bytes, signed, most significant first.
#[test]
fn an_i2c_temperature_sensor_is_flown_at_its_sim_address() {
    let (tcs_sim, at) = tcs_sim();
    let polled =
        "path: \"/dev/i2c-1\"\n                polling_interval: \"1 s\"";
    let given = format!("{polled}\n                sim_address: \"{at}\"");
    // The example's other chip, the power monitor, is left out: it has no
    // sim_address, so under simulate: all it is opened on the bus the
    // example names, and on a host with a bus of its own there that is a
    // real bus, which a test never writes a chip's setup to.
    let example = tcsos::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../examples/i2c/i2c.ytcs"
    ))
    .expect("the example reads");
    let from = example.find("  - type i2c:\n").expect("the monitor's type");
    let to = example
        .find("  - type i2c_tmass:")
        .expect("the sensor's type");
    let monitor = &example[from..to];
    let flown = Flown::fly_with(
        "i2c",
        60,
        (polled, &given, 1),
        &[
            (monitor, ""),
            ("world-in: [kelvin, monitor]", "world-in: [kelvin]"),
            ("    - { node: monitor, x: 34, y: 34 }\n", ""),
        ],
    );
    let ground = flown.ground_of("kelvin");

    // 25 degrees Celsius: 3200 counts of 7.8125 thousandths of a degree.
    let reading = 3200i16.to_be_bytes();
    let per_kelvin = tcsprotocol::unit::Unit::Kelvin.per_unit();
    let wanted = (298.15 * per_kelvin).round() as i32;
    let heard = heard_while(
        &ground,
        || {
            tcs_sim.send_to(&reading, at).expect("sent");
        },
        |datum| datum.len() == 4,
    );
    let got = i32::from_be_bytes(heard.try_into().expect("four bytes"));
    assert!(
        (got - wanted).abs() <= 1,
        "{got} micro-kelvin reached the ground, and {wanted} was wanted"
    );
}

/// A simulated USB device's readings reach the ground as tcs-sim sends
/// them: a desk's run reads it over UDP at its `sim_address`, which
/// tcspecial binds, tcs-sim speaking first, as a device that sends on its
/// own does.
#[test]
fn a_usb_device_is_flown_at_its_sim_address() {
    let (tcs_sim, at) = tcs_sim();
    let (sensor, device) = as_a_usb_device(&format!("sim_address: \"{at}\""));
    let flown = Flown::fly("iio", 40, (&sensor, &device, 1));
    let ground = flown.ground_of("sensor");

    let reading = b"spectrum 0042".to_vec();
    let heard = heard_while(
        &ground,
        || {
            tcs_sim.send_to(&reading, at).expect("sent");
        },
        |datum| !datum.is_empty(),
    );
    assert_eq!(uncounted(&heard), reading.as_slice());
}

/// A simulated Bluetooth sensor's value reaches the ground as tcs-sim
/// sends it, read at its interval or taken as notified: a desk's run
/// reaches it over UDP at its `sim_address`, there being no dummy
/// Bluetooth sensor.
#[test]
fn a_bluetooth_sensor_is_flown_at_its_sim_address() {
    for how in ["polling_interval: \"50 ms\"", "notify: \"true\""] {
        let (tcs_sim, at) = tcs_sim();
        let (sensor, device) =
            as_a_bluetooth_sensor(how, &format!("sim_address: \"{at}\""));
        let flown = Flown::fly("iio", 40, (&sensor, &device, 1));
        let ground = flown.ground_of("sensor");

        // A Temperature Measurement: flags, then 36.6 as an IEEE 11073
        // FLOAT, exponent -1.
        let reading = vec![0x00, 0x6e, 0x01, 0x00, 0xff];
        let heard = heard_while(
            &ground,
            || {
                tcs_sim.send_to(&reading, at).expect("sent");
            },
            |datum| !datum.is_empty(),
        );
        assert_eq!(uncounted(&heard), reading.as_slice(), "{how}");
    }
}
