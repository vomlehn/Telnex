//! tcspecial flown against the kernel's dummy devices for a CAN bus, a GPIO
//! chip, an I2C bus, an IIO sensor, a joystick, a PTP clock, a camera and
//! a USB device: what holds CAN, GPIO, I2C and IIO, which are supported,
//! and evdev, phc, v4l2 and usb, which are experimental, to the kernel's
//! interface. The IIO test needs a
//! kernel whose `iio_dummy` has a buffer, which a stock distribution kernel's
//! has not.
//!
//! Each test flies an example -- `examples/can`, `examples/gpio`,
//! `examples/i2c` or `examples/iio` -- with its sockets moved to ports nothing
//! holds and its device moved to the one this host has, and plays the
//! device's far end itself, through the kernel and not through tcs-sim:
//! frames on the virtual bus `vcan`, pulls and values of a `gpio-sim` chip's
//! lines, the registers of an `i2c-stub` bus's chips, the buffer of an
//! `iio_dummy` sensor, which the kernel fills itself, and the axes of a
//! joystick made through `uinput`, which the IIO example flies in place of
//! its sensor, evdev having no example of its own. What is checked is that
//! the device's data reaches the ground, and that the ground's commands reach
//! the device where the type has an output, which an I2C chip that is polled
//! and an IIO sensor have not.
//!
//! The devices need root to make, so every test here is ignored by a plain
//! `cargo test`, and `make kernel-dummies-test` runs them in a throwaway
//! virtual machine (tests/kernel-dummies/kernel-dummies-test): as its root it
//! makes the devices with tcs-helpers' `bin/mk-kernel-dummies all`, runs these
//! as the user, and takes the devices away again with
//! `bin/rm-kernel-dummies`. A test whose device is not there fails, saying
//! which and what makes it, so that a run never passes having tested
//! nothing. A kind of device this kernel cannot make -- IIO, on a stock
//! kernel -- is left out only by naming it in
//! `TCS_DUMMIES_LEFT_OUT` (see `tcs_testing::dummy_missing`), which `make
//! kernel-dummies-test LEFT_OUT=iio` sets; its test then passes, saying it
//! was left out.

use std::path::{Path, PathBuf};

use tcsprotocol::node::device::gpio;
use tcsprotocol::simulate::Host;

mod common;

use common::flown::{
    as_a_camera, as_a_clock, as_a_joystick, as_a_usb_device, heard_while,
    uncounted, Flown, PATIENCE,
};
use tcsos::linux::evdev::{MadeAxis, Uinput};
use tcsos::time::{Duration, Instant};
use tcspecial::node::device::evdev::EvdevEndpoint;
use tcsprotocol::node::device::evdev::Axis;

/// What makes every device here on the machine a test is run on, for a test
/// whose device is missing to name: from the tcspecial checkout, with the
/// tcs-helpers checkout beside it.
const MAKE: &str = "sudo ../tcs-helpers/bin/mk-kernel-dummies --on-this-host";

// ---------------------------------------------------------------- CAN

/// The identifiers the CAN example's devices use, an ODrive S1's as node 9:
/// its Heartbeat, which goes to the ground, and Set_Axis_State, which comes
/// from it.
const STATUS_ID: u32 = 0x121;
const COMMAND_ID: u32 = 0x127;

/// Finds a virtual CAN interface that is up, as tcspecial judges one.
///
/// # Returns
///
/// Its name.
///
/// # Errors
///
/// Why there is none, with what makes one.
fn virtual_can() -> Result<String, String> {
    let host = Host::this();
    let mut names: Vec<String> = tcsos::fs::read_dir("/sys/class/net")
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    for name in names {
        if !tcsprotocol::node::device::can::judged(&host, &name).is_dummy() {
            continue;
        }
        // A bus that is there and down binds a socket and then fails every
        // send, so only one that is up will do.
        if tcsos::linux::can::is_up(&name) {
            return Ok(name);
        }
    }
    Err(format!(
        "no virtual CAN interface is up on this host: make one with \
         `{MAKE} can`"
    ))
}

/// A member of a virtual bus, filtered to one identifier and sending with
/// it: the far end of a CAN device, as tcs-sim's CAN device is.
struct Bus(tcsos::linux::can::Bus);

impl Bus {
    /// Joins a bus.
    ///
    /// # Arguments
    ///
    /// * `interface` - The bus.
    /// * `can_id`    - The identifier received and sent with.
    ///
    /// # Returns
    ///
    /// The member, reading without waiting, so that a test looking for a
    /// frame can go on sending while it looks.
    ///
    /// # Panics
    ///
    /// If the socket cannot be put on the bus.
    fn on(interface: &str, can_id: u32) -> Bus {
        let settings = tcsos::linux::can::Settings {
            can_id,
            extended: false,
            fd: false,
            loopback: true,
        };
        Bus(tcsos::linux::can::Bus::join(interface, &settings)
            .unwrap_or_else(|refused| panic!("{interface}: {refused:?}")))
    }

    /// Sends one classic frame.
    ///
    /// # Arguments
    ///
    /// * `can_id` - The identifier, which is the one this member was made
    ///              with.
    /// * `data`   - What it carries.
    ///
    /// # Panics
    ///
    /// If the frame does not go.
    fn send(&self, can_id: u32, data: &[u8]) {
        let _ = can_id;
        assert_eq!(self.0.send(data).expect("a frame"), data.len());
    }

    /// A frame's data, where one has arrived.
    ///
    /// # Returns
    ///
    /// The data, or `None` where nothing has.
    fn received(&self) -> Option<Vec<u8>> {
        let mut data = [0u8; tcsos::linux::can::CLASSIC_BYTES];
        match self.0.receive(&mut data) {
            Ok(0) | Err(_) => None,
            Ok(got) => Some(data[..got].to_vec()),
        }
    }
}

#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn a_can_device_is_flown_over_a_virtual_bus() {
    let interface = match virtual_can() {
        Ok(interface) => interface,
        Err(why) => return tcs_testing::dummy_missing("can", &why),
    };

    // The motor: one socket for each of its identifiers, as tcspecial has.
    let status = Bus::on(&interface, STATUS_ID);
    let commands = Bus::on(&interface, COMMAND_ID);

    let flown =
        Flown::fly("can", 0, ("\"vcan0\"", &format!("\"{interface}\""), 2));
    let ground = flown.ground_of("motor_status");

    // A Heartbeat, sent until one reaches the ground: frames sent before
    // tcspecial had joined the bus reach nobody. No errors, the axis in
    // closed-loop control (8), the last procedure a success and the
    // trajectory done.
    let reading = [0, 0, 0, 0, 8, 0, 1, 0];
    // Bytes, which reach the ground after the count of them, in groups of
    // seven bits.
    heard_while(
        &ground,
        || status.send(STATUS_ID, &reading),
        |datum| datum[..1] == [8] && datum[1..] == reading,
    );

    // A command, sent up once, on the bus as a frame carrying the command
    // identifier: Set_Axis_State, closed-loop control, little endian.
    let run = [8, 0, 0, 0];
    flown.command(&run);
    tcs_testing::readable(
        tcsos::wait::Waitable::source(&commands.0),
        PATIENCE,
        "the command's frame on the bus",
    );
    assert_eq!(
        commands.received().as_deref(),
        Some(&run[..]),
        "the command, as a frame"
    );
}

// ---------------------------------------------------------------- GPIO

/// Held by a test while it flies a gpio-sim chip: the tests share the one
/// chip, and its line 0 can be asked for by one tcspecial at a time.
static CHIP: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A gpio-sim chip this user may use: its device, and its first two lines'
/// directories, where a line's pull is set and its value read.
struct Chip {
    device: String,
    lines: [PathBuf; 2],
}

impl Chip {
    /// Pulls the switch's line, line 0, high or low.
    ///
    /// # Arguments
    ///
    /// * `high` - Up, where true; down, where false.
    fn pull(&self, high: bool) {
        tcsos::fs::write(
            self.lines[0].join("pull"),
            if high { "pull-up" } else { "pull-down" },
        )
        .expect("the switch's line is pulled");
    }

    /// What the lamp's line, line 1, is: what the vehicle drove it to.
    ///
    /// # Returns
    ///
    /// Its value as gpio-sim says it, `0` or `1`.
    fn lamp(&self) -> String {
        tcsos::fs::read_to_string(self.lines[1].join("value"))
            .expect("the lamp's line reads")
            .trim()
            .to_string()
    }
}

/// Finds a chip of the kernel's gpio-sim, as tcspecial judges one, whose
/// device and first line's pull are this user's to use and which has the
/// two lines the example names.
///
/// # Returns
///
/// The chip.
///
/// # Errors
///
/// Why there is none, with what makes one.
fn gpio_sim() -> Result<Chip, String> {
    let host = Host::this();
    let chips = gpio::simulated_chips(Path::new(gpio::SIM_DEVICES));
    if chips.is_empty() {
        return Err(format!(
            "no gpio-sim chip is on this host: make one with `{MAKE} gpio`"
        ));
    }

    for (name, dir) in chips {
        let device = format!("/dev/{name}");
        if !gpio::judged(&host, &device).is_dummy() {
            continue;
        }
        let lines = [dir.join("sim_gpio0"), dir.join("sim_gpio1")];
        if !lines.iter().all(tcsos::fs::is_dir) {
            continue;
        }
        // Opened to see, and closed: whether this user may is the question,
        // and nothing is asked of the chip.
        let usable = tcsos::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&device)
            .is_ok()
            && tcsos::fs::OpenOptions::new()
                .write(true)
                .open(lines[0].join("pull"))
                .is_ok();
        if usable {
            return Ok(Chip { device, lines });
        }
    }
    Err(format!(
        "a gpio-sim chip is on this host, but none with two lines whose \
         device and line 0's pull are this user's to use: remake it with \
         `{MAKE} gpio`, which gives it to the user who runs it"
    ))
}

/// The switch's edges reach the ground as records, and the ground's 1 and 0
/// drive the lamp, on a chip of the kernel's gpio-sim.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn a_gpio_device_is_flown_on_a_simulated_chip() {
    let _chip = CHIP.lock().unwrap_or_else(|held| held.into_inner());
    let chip = match gpio_sim() {
        Ok(chip) => chip,
        Err(why) => return tcs_testing::dummy_missing("gpio", &why),
    };

    // Low before tcspecial asks for the line, so that a report of it high
    // is one of the pull up.
    chip.pull(false);

    let flown = Flown::fly(
        "gpio",
        20,
        ("\"/dev/gpiochip1\"", &format!("\"{}\"", chip.device), 2),
    );
    let ground = flown.ground_of("switch");

    // The line is pulled up, and a report of it high arrives. Every report
    // on the way is held to the form the type promises: the u8 the
    // switch's one line is bit 0 of.
    heard_while(
        &ground,
        || chip.pull(true),
        |datum| {
            assert_eq!(datum.len(), 1, "a line's report is a u8: {datum:?}");
            assert!(datum[0] <= 1, "one line is bit 0 alone, not {datum:?}");
            datum[0] == 1
        },
    );
    chip.pull(false);

    // The lamp lit, and put out, by what the ground sends.
    // The lamp's one line is driven with a u8, its bit 0 the line.
    lamp_until(&flown, &chip, 1);
    lamp_until(&flown, &chip, 0);
}

/// Sends the lamp a level and waits until its line reads back at it.
///
/// Reading a driven line back is how a GPIO output is confirmed, since the
/// input circuitry is apart from the output driver. gpio-sim gives no notice
/// of a line's value changing, and a gpio_out tells the ground nothing of a
/// drive, so there is nothing to block on: the value is read back every
/// [`LAMP_READ_EVERY`] until it is the level. The one wait here that looks
/// rather than blocks, for want of anything in the kernel to wait on.
///
/// # Arguments
///
/// * `flown` - The example, flying.
/// * `chip`  - The chip the lamp is on.
/// * `level` - The level sent.
///
/// # Panics
///
/// If the line is not at the level within PATIENCE.
fn lamp_until(flown: &Flown, chip: &Chip, level: u8) {
    flown.command(&[level]);
    let wanted = level.to_string();
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        if chip.lamp() == wanted {
            return;
        }
        tcsos::thread::sleep(LAMP_READ_EVERY);
    }
    panic!("the lamp's line did not go to {level}");
}

/// How often the lamp's line is read back while it is waited for: a device
/// that never announces its value is read at an interval stated for it, and
/// this is the one the user chose (2026-12-12). It adds up to a second to
/// each wait, well inside [`PATIENCE`].
const LAMP_READ_EVERY: Duration = Duration::from_secs(1);

/// A GPIO device reports what its lines are every `state_interval`, with
/// nothing to wake it: the gpio example's switch, reported every fifth of a
/// second, is heard high and then low with the line held still between.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn a_gpio_device_read_for_its_state_reports_it_on_its_interval() {
    let _chip = CHIP.lock().unwrap_or_else(|held| held.into_inner());
    let chip = match gpio_sim() {
        Ok(chip) => chip,
        Err(why) => return tcs_testing::dummy_missing("gpio", &why),
    };
    chip.pull(true);

    let flown = Flown::fly_with(
        "gpio",
        20,
        ("\"/dev/gpiochip1\"", &format!("\"{}\"", chip.device), 2),
        &[(
            "        state_interval: \"500 ms\"\n",
            "        state_interval: \"200 ms\"\n",
        )],
    );
    let ground = flown.ground_of("switch");

    for level in [1u32, 0] {
        chip.pull(level == 1);
        heard_while(&ground, || {}, |datum| datum == [level as u8]);
    }
}

/// A line that is both driven and reported, a gpio_inout: the gpio example's
/// lamp, made one, drives its line to what the ground sends and tells the
/// ground what it was last told on its interval.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn a_gpio_device_driven_and_reported_drives_its_line_and_reports_it() {
    let _chip = CHIP.lock().unwrap_or_else(|held| held.into_inner());
    let chip = match gpio_sim() {
        Ok(chip) => chip,
        Err(why) => return tcs_testing::dummy_missing("gpio", &why),
    };

    // The lamp, a gpio_out in the example, as a gpio_inout reporting every
    // fifth of a second to the gateway, which takes it.
    let flown = Flown::fly_with(
        "gpio",
        20,
        ("\"/dev/gpiochip1\"", &format!("\"{}\"", chip.device), 2),
        &[
            ("  - type gpio_out:\n", "  - type gpio_inout:\n"),
            (
                "          - part tps22918:\n",
                "          - part tps2553-1:\n",
            ),
            (
                "                moc-in: [gateway]\n",
                "                moc-in: [gateway]\n\
                 \x20               state_interval: \"200 ms\"\n\
                 \x20               world-out:\n\
                 \x20                 - gateway.lamp\n",
            ),
            (
                "        world-in: [switch]\n",
                "        world-in: [lamp, switch]\n",
            ),
        ],
    );
    let ground = flown.ground_of("lamp");

    // Each level sent up once, and then heard reported: the report is of
    // what the line was last told, made only once the drive has reached
    // the kernel, so the line is at the level when it comes.
    for level in [1u8, 0] {
        heard_while(
            &ground,
            || flown.command(&[level]),
            |datum| datum == [level],
        );
        assert_eq!(chip.lamp(), level.to_string(), "the lamp's line");
    }
}

// ---------------------------------------------------------------- I2C

/// Held by a test while it flies the i2c-stub bus: the tests share its chips'
/// registers.
static STUB: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A chip of the kernel's i2c-stub, whose registers a test writes as the
/// chip's far end and reads to see what the vehicle wrote.
struct StubChip {
    bus: tcsos::fs::File,
}

impl StubChip {
    /// Opens the bus and points it at one of its chips.
    ///
    /// # Arguments
    ///
    /// * `bus`     - The bus's device, such as `/dev/i2c-0`.
    /// * `address` - The chip's address, one the stub was loaded with.
    ///
    /// # Returns
    ///
    /// The chip.
    ///
    /// # Panics
    ///
    /// If the bus does not open or take the address.
    fn at(bus: &str, address: u16) -> StubChip {
        let bus_file = tcsos::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(bus)
            .unwrap_or_else(|e| panic!("{bus}: {e}"));
        tcsos::linux::i2c::set_address(&bus_file, address)
            .unwrap_or_else(|e| panic!("{bus} at {address:#04x}: {e}"));
        StubChip { bus: bus_file }
    }

    /// Writes a two-byte register, as an SMBus word.
    ///
    /// # Arguments
    ///
    /// * `register` - The register.
    /// * `value`    - Its bytes, in the order the chip sends them.
    fn write_word(&self, register: u8, value: [u8; 2]) {
        tcsos::linux::i2c::write_word(&self.bus, register, value)
            .expect("a register written");
    }

    /// Reads a two-byte register, as an SMBus word.
    ///
    /// # Arguments
    ///
    /// * `register` - The register.
    ///
    /// # Returns
    ///
    /// Its bytes, in the order the chip sends them.
    fn read_word(&self, register: u8) -> [u8; 2] {
        tcsos::linux::i2c::read_word(&self.bus, register)
            .expect("a register read")
    }

    /// Writes registers from `register` on, as an SMBus I2C block, as a
    /// device read as a stream is read.
    ///
    /// # Arguments
    ///
    /// * `register` - The first register.
    /// * `bytes`    - What they hold.
    fn write_block(&self, register: u8, bytes: &[u8]) {
        tcsos::linux::i2c::write_block(&self.bus, register, bytes)
            .expect("registers written");
    }
}

/// Finds the kernel's i2c-stub bus, as tcspecial judges one, that this user
/// may open.
///
/// # Returns
///
/// Its device, such as `/dev/i2c-0`.
///
/// # Errors
///
/// Why there is none, with what makes one.
fn i2c_stub() -> Result<String, String> {
    let host = Host::this();
    let mut names: Vec<String> = tcsos::fs::read_dir("/sys/class/i2c-dev")
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    let mut stubs = 0;
    for name in names {
        let device = format!("/dev/{name}");
        if !tcsprotocol::node::device::i2c::judged(&host, &device).is_dummy() {
            continue;
        }
        stubs += 1;
        // Opened to see, and closed: whether this user may is the question.
        if tcsos::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&device)
            .is_ok()
        {
            return Ok(device);
        }
    }
    if stubs == 0 {
        Err(format!(
            "no i2c-stub bus is on this host: make one with `{MAKE} i2c`"
        ))
    } else {
        Err(format!(
            "an i2c-stub bus is on this host, but none this user may open: \
             remake it with `{MAKE} i2c`, which gives it to the user who runs \
             it"
        ))
    }
}

/// A register-mapped I2C device, the i2c example's INA226 on the kernel's
/// i2c-stub: its setup is written when it is opened, and its bus voltage
/// register, read at each poll, reaches the ground.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn an_i2c_device_is_set_up_and_read_on_the_stub_bus() {
    let _stub = STUB.lock().unwrap_or_else(|held| held.into_inner());
    let bus = match i2c_stub() {
        Ok(bus) => bus,
        Err(why) => return tcs_testing::dummy_missing("i2c", &why),
    };
    let monitor = StubChip::at(&bus, 0x40);
    // Not the setup's value, so that reading it afterwards shows the
    // vehicle wrote it; and a bus voltage the ground can know.
    monitor.write_word(0x00, [0, 0]);
    let volts = [0x12, 0x34];
    monitor.write_word(0x02, volts);

    let flown =
        Flown::fly("i2c", 60, ("\"/dev/i2c-1\"", &format!("\"{bus}\""), 2));
    let ground = flown.ground_of("monitor");

    heard_while(&ground, || {}, |datum| datum == volts);
    assert_eq!(
        monitor.read_word(0x00),
        [0x41, 0x27],
        "the configuration register, which setup writes 0x4127"
    );
}

/// A temperature sensor on a thermal mass on the kernel's i2c-stub, the i2c
/// example's TMP117: its two bytes, read as a stream, reach the ground through
/// a to_kelvin node as a temperature.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn an_i2c_temperature_sensor_is_read_on_the_stub_bus() {
    let _stub = STUB.lock().unwrap_or_else(|held| held.into_inner());
    let bus = match i2c_stub() {
        Ok(bus) => bus,
        Err(why) => return tcs_testing::dummy_missing("i2c", &why),
    };
    // 25 degrees Celsius: 3200 counts of 7.8125 thousandths of a degree,
    // most significant byte first, as the TMP117 sends them.
    StubChip::at(&bus, 0x48).write_block(0, &3200i16.to_be_bytes());

    let flown =
        Flown::fly("i2c", 60, ("\"/dev/i2c-1\"", &format!("\"{bus}\""), 2));
    let ground = flown.ground_of("kelvin");

    // A temperature reaches the ground as a signed 32-bit count of
    // micro-kelvin, most significant byte first.
    let per_kelvin = tcsprotocol::unit::Unit::Kelvin.per_unit();
    let wanted = (298.15 * per_kelvin).round() as i64;
    heard_while(
        &ground,
        || {},
        |datum| {
            assert_eq!(datum.len(), 4, "a temperature is 4 bytes: {datum:?}");
            let got = i32::from_be_bytes(datum.try_into().expect("4 bytes"));
            (i64::from(got) - wanted).abs() <= 1
        },
    );
}

// ---------------------------------------------------------------- IIO

/// A sensor of the kernel's iio_dummy with its buffer enabled, and how many
/// bytes one of its sample sets takes.
struct Sensor {
    device: String,
    scan_bytes: usize,
}

/// Works out how many bytes one sample set of a buffer takes, from the
/// channels enabled in it.
///
/// Each enabled channel's `_type` says its storage, such as `le:s16/16>>0`
/// for sixteen bits, and each is aligned to its own size, which is how the
/// kernel packs a scan.
///
/// # Arguments
///
/// * `scan` - The directory the channels' `_en` and `_type` files are in.
///
/// # Returns
///
/// The bytes in one set; 0 if no channel is enabled.
fn scan_bytes(scan: &Path) -> usize {
    let mut enabled: Vec<(usize, usize)> = Vec::new();
    for entry in tcsos::fs::read_dir(scan).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(channel) = name.strip_suffix("_en") else {
            continue;
        };
        let on = tcsos::fs::read_to_string(entry.path()).unwrap_or_default();
        if on.trim() != "1" {
            continue;
        }
        let index =
            tcsos::fs::read_to_string(scan.join(format!("{channel}_index")))
                .ok()
                .and_then(|index| index.trim().parse().ok())
                .unwrap_or(usize::MAX);
        let storage =
            tcsos::fs::read_to_string(scan.join(format!("{channel}_type")))
                .ok()
                .and_then(|kind| {
                    let bits = kind.split('/').nth(1)?.split(">>").next()?;
                    bits.trim().parse::<usize>().ok()
                })
                .unwrap_or(0);
        enabled.push((index, storage / 8));
    }
    // In the order of their indices, which is the order they are packed in.
    enabled.sort();
    let mut bytes: usize = 0;
    let mut widest = 1;
    for (_, size) in enabled {
        if size == 0 {
            continue;
        }
        bytes = bytes.div_ceil(size) * size + size;
        widest = widest.max(size);
    }
    // And the set as a whole to its widest, so that the next set's first
    // channel is aligned too.
    bytes.div_ceil(widest) * widest
}

/// Finds a sensor of the kernel's iio_dummy, as tcspecial judges one, whose
/// buffer is enabled and whose device this user may read.
///
/// # Returns
///
/// The sensor.
///
/// # Errors
///
/// Why there is none, with what makes one.
fn iio_dummy() -> Result<Sensor, String> {
    let host = Host::this();
    let mut devices: Vec<PathBuf> = tcsos::fs::read_dir("/sys/bus/iio/devices")
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| {
                    path.file_name().is_some_and(|n| {
                        n.to_string_lossy().starts_with("iio:")
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    devices.sort();

    let mut unbuffered = false;
    for sys in devices {
        let node = sys.file_name().expect("a name").to_string_lossy();
        let device = format!("/dev/{node}");
        if !tcsos::fs::path_exists(Path::new(&device)) {
            // A dummy without a buffer has no device node at all, which is
            // what an iio_dummy built without its buffer makes.
            let name =
                tcsos::fs::read_to_string(sys.join("name")).unwrap_or_default();
            unbuffered |= !name.trim().is_empty()
                && tcsos::fs::is_dir(
                    Path::new("/sys/kernel/config/iio/devices/dummy")
                        .join(name.trim()),
                );
            continue;
        }
        if !tcsprotocol::node::device::iio::is_dummy(&host, &device) {
            continue;
        }
        let (scan, enable) = if tcsos::fs::is_dir(sys.join("buffer0")) {
            (sys.join("buffer0"), sys.join("buffer0/enable"))
        } else {
            (sys.join("scan_elements"), sys.join("buffer/enable"))
        };
        let enabled = tcsos::fs::read_to_string(&enable).unwrap_or_default();
        if enabled.trim() != "1" {
            return Err(format!(
                "{device} is an iio_dummy sensor whose buffer is not enabled: \
                 remake it with `{MAKE} iio`, which enables it"
            ));
        }
        if tcsos::fs::File::open(&device).is_err() {
            return Err(format!(
                "{device} is an iio_dummy sensor that is not this user's to \
                 read: remake it with `{MAKE} iio`, which gives it to the \
                 user who runs it"
            ));
        }
        let scan_bytes = scan_bytes(&scan);
        if scan_bytes == 0 {
            return Err(format!(
                "{device} is an iio_dummy sensor with no channel enabled: \
                 remake it with `{MAKE} iio`, which enables them"
            ));
        }
        return Ok(Sensor { device, scan_bytes });
    }
    if unbuffered {
        return Err(
            "an iio_dummy sensor is on this host, but with no buffer to read: \
             this kernel's iio_dummy was built without \
             CONFIG_IIO_SIMPLE_DUMMY_BUFFER, and one built with it is needed"
                .to_string(),
        );
    }
    Err(format!(
        "no iio_dummy sensor is on this host: make one with `{MAKE} iio`, on \
         a kernel whose iio_dummy was built with CONFIG_IIO_SIMPLE_DUMMY_BUFFER"
    ))
}

/// The sensor's samples reach the ground, in whole sample sets, from the
/// buffer of a sensor of the kernel's iio_dummy, which the kernel fills
/// from its own trigger.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn an_iio_device_is_flown_on_a_dummy_sensor() {
    let sensor = match iio_dummy() {
        Ok(sensor) => sensor,
        Err(why) => return tcs_testing::dummy_missing("iio", &why),
    };

    let flown = Flown::fly(
        "iio",
        40,
        ("\"/dev/iio:device1\"", &format!("\"{}\"", sensor.device), 1),
    );
    let ground = flown.ground_of("sensor");

    // Nothing to poke: the kernel's trigger fills the buffer on its own.
    let heard = heard_while(&ground, || {}, |datum| !datum.is_empty());
    let got = uncounted(&heard);
    assert_eq!(
        got.len() % sensor.scan_bytes,
        0,
        "{} bytes is not a whole number of {}-byte sample sets",
        got.len(),
        sensor.scan_bytes
    );
}

// ---------------------------------------------------------------- evdev

/// The axes the joystick here is made with: `ABS_X` from -100 to 100 and
/// `ABS_Y` from 0 to 100, as `common::flown::as_a_joystick` names them.
const STICK: [MadeAxis; 2] = [
    MadeAxis {
        code: 0x00,
        minimum: -100,
        maximum: 100,
    },
    MadeAxis {
        code: 0x01,
        minimum: 0,
        maximum: 100,
    },
];

/// Makes a joystick through the kernel's uinput, named as tcs-sim names
/// the event devices it makes, so that tcspecial judges it a dummy device.
///
/// # Arguments
///
/// * `axes` - Its axes, each with the range it states.
///
/// # Returns
///
/// The joystick, which lives while it is held.
///
/// # Errors
///
/// Why it could not be made, with what gives this user `/dev/uinput`.
fn uinput_stick(axes: &[MadeAxis]) -> Result<Uinput, String> {
    let stick = Uinput::create("tcs-sim joystick", axes).map_err(|e| {
        format!(
            "cannot make an event device through /dev/uinput: {e}. Give this \
             user /dev/uinput with `{MAKE} uinput`"
        )
    })?;
    // Given to this user by udev just after the kernel makes it, root's.
    stick.wait_until_readable(PATIENCE).map_err(|e| {
        format!(
            "{} was made, and is not this user's to read: {e}. Give this user \
             the event devices tcs-sim makes with `{MAKE} uinput`",
            stick.path()
        )
    })?;
    if !tcsprotocol::node::device::evdev::judged(&Host::this(), stick.path())
        .is_dummy()
    {
        return Err(format!(
            "{} was made through uinput and is not judged a dummy device",
            stick.path()
        ));
    }
    Ok(stick)
}

/// A joystick's axes, moved, reach the ground as the stick stands, four
/// bytes an axis, most significant first, each in the range it states: the
/// event device the kernel makes through uinput, read as a real one is.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn an_evdev_device_is_flown_on_a_uinput_joystick() {
    let mut stick = match uinput_stick(&STICK) {
        Ok(stick) => stick,
        Err(why) => return tcs_testing::dummy_missing("uinput", &why),
    };

    let (sensor, joystick) =
        as_a_joystick(&format!("path: \"{}\"", stick.path()));
    let flown = Flown::fly("iio", 40, (&sensor, &joystick, 1));
    let ground = flown.ground_of("sensor");

    // Hard left and three quarters forward: the readings already coming
    // down are the stick at rest, and the one wanted is the stick moved.
    let moved: Vec<u8> =
        [(-100i32).to_be_bytes(), 75i32.to_be_bytes()].concat();
    let heard = heard_while(
        &ground,
        || {
            stick
                .set(&[(0x00, -100), (0x01, 75)])
                .expect("the stick moves")
        },
        |datum| uncounted(datum) == moved.as_slice(),
    );
    assert_eq!(uncounted(&heard), moved.as_slice());
}

/// An event device whose axis states another range than the configuration
/// gives it is refused as it is opened, naming the axis and both ranges;
/// and so is one without an axis the configuration names.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn an_evdev_device_with_another_range_or_no_such_axis_is_refused() {
    // Its Y from 0 to 255, where the configuration says 0 to 100.
    let wide = [
        STICK[0],
        MadeAxis {
            maximum: 255,
            ..STICK[1]
        },
    ];
    let stick = match uinput_stick(&wide) {
        Ok(stick) => stick,
        Err(why) => return tcs_testing::dummy_missing("uinput", &why),
    };
    let axis = |code: u16, minimum: i32, maximum: i32| Axis {
        code,
        minimum,
        maximum,
    };
    let refused = |axes: Vec<Axis>| {
        let config = tcsprotocol::EvdevConfig {
            path: stick.path().to_string(),
            axes,
        };
        match EvdevEndpoint::new("stick", &config) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("{} was opened as {:?}", stick.path(), config.axes),
        }
    };

    let said = refused(vec![axis(0x00, -100, 100), axis(0x01, 0, 100)]);
    assert!(
        said.contains("ABS_Y")
            && said.contains("from 0 to 255")
            && said.contains("0 to 100"),
        "{said}"
    );
    let said = refused(vec![axis(0x06, 0, 100)]);
    assert!(said.contains("has no axis ABS_THROTTLE"), "{said}");
}

// ---------------------------------------------------------------- phc

/// Finds the dummy PTP clock tcs-helpers' `bin/mkphc` makes: a netdevsim
/// device's, which the kernel calls a Mock-up PTP clock, and which
/// tcspecial must judge a dummy device.
///
/// # Returns
///
/// The clock's device, `/dev/ptpN`.
///
/// # Errors
///
/// Why there is none, or why it is not this user's to read, with what
/// makes one.
fn mock_clock() -> Result<String, String> {
    use tcsprotocol::node::device::phc::{judged, DUMMY_CLOCK_NAME};
    let mut found = None;
    for entry in tcsos::fs::read_dir("/sys/class/ptp")
        .map_err(|e| format!("this kernel has no PTP clocks: {e}"))?
    {
        let entry = entry.map_err(|e| format!("cannot list them: {e}"))?;
        let name = tcsos::fs::read_to_string(entry.path().join("clock_name"))
            .unwrap_or_default();
        if name.trim_end() == DUMMY_CLOCK_NAME {
            found =
                Some(format!("/dev/{}", entry.file_name().to_string_lossy()));
        }
    }
    let path = found.ok_or_else(|| {
        format!("there is no {DUMMY_CLOCK_NAME}: make one with `{MAKE} phc`")
    })?;
    tcsos::fs::File::open(&path).map_err(|e| {
        format!(
            "{path} is not this user's to read: {e}. Give it to this user \
             with `{MAKE} phc`"
        )
    })?;
    if !judged(&Host::this(), &path).is_dummy() {
        return Err(format!(
            "{path} is a {DUMMY_CLOCK_NAME} and is not judged a dummy device"
        ));
    }
    Ok(path)
}

/// A netdevsim device's clock is read, its basic way found as it is
/// opened, and its readings reach the ground: a time that moves on as the
/// clock runs, and an offset that is that time less the system's realtime
/// clock's. The mock starts at nought as it is made, so its time is no more
/// than the machine has been up, and its offset is about minus the
/// system's time since 1970.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn a_phc_device_is_flown_on_a_netdevsim_clock() {
    let path = match mock_clock() {
        Ok(path) => path,
        Err(why) => return tcs_testing::dummy_missing("phc", &why),
    };

    // The way the mock is read: its driver gives neither cross-timestamps
    // nor close readings, so the basic one.
    let clock = tcsos::linux::phc::Clock::open(&path).expect("the clock opens");
    assert_eq!(clock.measure(), tcsos::linux::phc::Measure::Basic);

    let (sensor, replaced) = as_a_clock(&format!("path: \"{path}\""));
    let flown = Flown::fly("iio", 40, (&sensor, &replaced, 1));
    let ground = flown.ground_of("sensor");

    let reading = |datum: &[u8]| -> Option<(i64, i64)> {
        let bytes: [u8; 16] = uncounted(datum).try_into().ok()?;
        let (time, offset) = bytes.split_at(8);
        Some((
            i64::from_be_bytes(time.try_into().ok()?),
            i64::from_be_bytes(offset.try_into().ok()?),
        ))
    };
    let first = heard_while(&ground, || {}, |datum| reading(datum).is_some());
    let (time, offset) = reading(&first).expect("a reading");
    let second = heard_while(
        &ground,
        || {},
        |datum| reading(datum).is_some_and(|(later, _)| later > time),
    );
    let (later, _) = reading(&second).expect("a reading");
    assert!(later > time, "the clock went from {time} to {later}");

    // Started at nought when bin/mkphc made it, after the machine started.
    let uptime = tcsos::fs::read_to_string("/proc/uptime").expect("uptime");
    let up: f64 = uptime
        .split_whitespace()
        .next()
        .and_then(|s| s.parse().ok())
        .expect("uptime in seconds");
    assert!(
        time >= 0 && (time as f64) < up * 1e9,
        "the clock says {time} ns, and the machine has been up {up} s"
    );
    // Its time less the system's, the system's read here a little later.
    let system = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970")
        .as_nanos() as i64;
    let apart = (time - offset) - system;
    assert!(
        apart.abs() < 60_000_000_000,
        "the offset {offset} ns does not make the clock's {time} ns the \
         system's {system} ns: they are {apart} ns apart"
    );
}

// ---------------------------------------------------------------- v4l2

/// Finds the dummy camera tcs-helpers' `bin/mkvivid` makes: the video
/// capture device of vivid, the kernel's virtual video driver, given one
/// HDMI input, which scales to any frame, and which tcspecial must judge a
/// dummy device.
///
/// # Returns
///
/// The camera's device, `/dev/videoN`.
///
/// # Errors
///
/// Why there is none, or why it is not this user's to open, with what
/// makes one.
fn vivid_camera() -> Result<String, String> {
    use tcsprotocol::node::device::v4l2::{judged, DUMMY_DRIVER};
    let mut found = None;
    for entry in tcsos::fs::read_dir("/sys/class/video4linux")
        .map_err(|e| format!("this kernel has no video devices: {e}"))?
    {
        let entry = entry.map_err(|e| format!("cannot list them: {e}"))?;
        let name = tcsos::fs::read_to_string(entry.path().join("name"))
            .unwrap_or_default();
        let name = name.trim_end();
        if name.starts_with(&format!("{DUMMY_DRIVER}-"))
            && name.ends_with("-vid-cap")
        {
            found =
                Some(format!("/dev/{}", entry.file_name().to_string_lossy()));
        }
    }
    let path = found.ok_or_else(|| {
        format!(
            "there is no capture device of {DUMMY_DRIVER}: make one with \
             `{MAKE} v4l2`"
        )
    })?;
    tcsos::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| {
            format!(
                "{path} is not this user's to open: {e}. Give it to this \
                 user with `{MAKE} v4l2`"
            )
        })?;
    if !judged(&Host::this(), &path).is_dummy() {
        return Err(format!(
            "{path} is a capture device of {DUMMY_DRIVER} and is not judged \
             a dummy device"
        ));
    }
    Ok(path)
}

/// A vivid camera streams 160 by 120 grey frames, and its newest reaches
/// the ground whole: 19200 bytes of vivid's test pattern, colour bars,
/// which in grey are not all one shade.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn a_v4l2_device_is_flown_on_a_vivid_camera() {
    let path = match vivid_camera() {
        Ok(path) => path,
        Err(why) => return tcs_testing::dummy_missing("v4l2", &why),
    };
    let (sensor, replaced) = as_a_camera(&format!("path: \"{path}\""));
    let flown = Flown::fly("iio", 40, (&sensor, &replaced, 1));
    let ground = flown.ground_of("sensor");

    let heard = heard_while(&ground, || {}, |datum| !datum.is_empty());
    let frame = uncounted(&heard);
    assert_eq!(frame.len(), 160 * 120, "a frame of {} bytes", frame.len());
    assert!(
        frame.iter().any(|&shade| shade != frame[0]),
        "every pixel of the frame is {}: no test pattern",
        frame[0]
    );
}

/// A camera asked for a frame it will not give is refused as it is opened,
/// naming what it gave instead: vivid gives no MJPG.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn a_v4l2_device_that_will_not_give_the_frame_is_refused() {
    let path = match vivid_camera() {
        Ok(path) => path,
        Err(why) => return tcs_testing::dummy_missing("v4l2", &why),
    };
    let config = tcsprotocol::V4l2Config {
        path,
        width: 160,
        height: 120,
        pixel_format: "MJPG".to_string(),
        buffers: 2,
    };
    let said = match tcspecial::node::device::v4l2::V4l2Endpoint::new(
        "camera", &config,
    ) {
        Err(e) => format!("{e}"),
        Ok(_) => panic!("vivid gave an MJPG frame"),
    };
    assert!(
        said.contains("was asked for a 160 by 120 MJPG frame and gave"),
        "{said}"
    );
}

// ---------------------------------------------------------------- USB

/// The IDs the played device gives: pid.codes' test vendor and product,
/// which no real device answers to.
const USB_VENDOR: u16 = 0x1209;
const USB_PRODUCT: u16 = 0x0001;

/// The usbfs directories of dummy_hcd's buses, where the device played
/// will appear: watched before it is plugged in, so that udev's handing its
/// node over is not missed.
///
/// # Returns
///
/// Each, `/dev/bus/usb/BBB`.
///
/// # Errors
///
/// Why there is none, with what makes one.
fn dummy_buses() -> Result<Vec<PathBuf>, String> {
    use tcsprotocol::node::device::usb::DUMMY_DRIVER;
    let platform = Path::new("/sys/bus/platform/devices");
    let mut buses = Vec::new();
    for entry in tcsos::fs::read_dir(platform)
        .map_err(|e| format!("cannot list {}: {e}", platform.display()))?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(&format!("{DUMMY_DRIVER}.")) {
            continue;
        }
        for hub in tcsos::fs::read_dir(entry.path())
            .map_err(|e| format!("cannot list {name}: {e}"))?
            .flatten()
        {
            let number = tcsos::fs::read_to_string(hub.path().join("busnum"));
            if let Ok(number) = number {
                let number: u32 = number.trim().parse().map_err(|_| {
                    format!("{name}'s busnum is not a number: {number}")
                })?;
                buses.push(PathBuf::from(format!("/dev/bus/usb/{number:03}")));
            }
        }
    }
    if buses.is_empty() {
        return Err(format!(
            "there is no {DUMMY_DRIVER} host controller: make one with \
             `{MAKE} usb`"
        ));
    }
    Ok(buses)
}

/// Plugs a device in on dummy_hcd, played by this process through
/// raw-gadget, and waits until the host has configured it and udev has
/// given its usbfs node to this user.
///
/// The device has a bulk IN endpoint, 0x81, and a bulk OUT one, 0x02, on a
/// vendor-specific interface that no kernel driver binds.
///
/// # Returns
///
/// The device, which is played until this process ends: raw-gadget has no
/// way to unplug it while its control requests are answered.
///
/// # Errors
///
/// Why it could not be played, with what lets this user play one.
fn usb_gadget() -> Result<tcsos::linux::raw_gadget::Gadget, String> {
    use tcsos::linux::raw_gadget::{Gadget, MadeDevice, MadeEndpoint};
    use tcsos::linux::usbfs::{find, Wanted};
    let buses = dummy_buses()?;
    let dirs: Vec<&Path> = buses.iter().map(PathBuf::as_path).collect();
    // Watched before the device is plugged in: see `DirWatch::until`.
    let watch = tcsos::linux::fs::DirWatch::new(
        &dirs,
        tcsos::linux::fs::Changes::Attributes,
    )
    .map_err(|e| format!("cannot watch {buses:?}: {e}"))?;
    let gadget = Gadget::plug_in(MadeDevice {
        vendor: USB_VENDOR,
        product: USB_PRODUCT,
        name: "tcspecial test device".to_string(),
        serial: "kernel-dummies".to_string(),
        endpoints: vec![
            MadeEndpoint {
                address: 0x81,
                interrupt: false,
                max_packet: 512,
            },
            MadeEndpoint {
                address: 0x02,
                interrupt: false,
                max_packet: 512,
            },
        ],
    })
    .map_err(|e| {
        format!(
            "cannot play a USB device through /dev/raw-gadget: {e}. Load \
             dummy_hcd and raw_gadget, and give this user /dev/raw-gadget, \
             with `{MAKE} usb`"
        )
    })?;
    gadget.configured()?;
    let wanted = Wanted {
        vendor: USB_VENDOR,
        product: USB_PRODUCT,
        serial: None,
    };
    let found = find(Path::new("/sys"), &wanted)
        .map_err(|e| format!("the device played was not found: {e:?}"))?;
    if !tcsprotocol::node::device::usb::judged(
        &Host::this(),
        &tcsprotocol::UsbConfig {
            vendor: USB_VENDOR,
            product: USB_PRODUCT,
            serial: None,
            in_endpoint: None,
            out_endpoint: None,
            in_transfer: 0,
        },
    )
    .is_dummy()
    {
        return Err(format!(
            "{} is on {} and is not judged a dummy device",
            found.path.display(),
            found.sys.display()
        ));
    }
    // Made root's, and given to this user by udev just after.
    let mut refused = None;
    let opened = watch
        .until(PATIENCE, || {
            match tcsos::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&found.path)
            {
                Ok(_) => Some(()),
                Err(e) => {
                    refused = Some(e);
                    None
                }
            }
        })
        .map_err(|e| format!("cannot wait for udev: {e}"))?;
    if opened.is_none() {
        return Err(format!(
            "{} was plugged in, and is not this user's to open: {refused:?}. \
             Give this user the devices on dummy_hcd with `{MAKE} usb`",
            found.path.display()
        ));
    }
    Ok(gadget)
}

/// A USB device played through raw-gadget is read and written as a real
/// one is: what it sends from its IN endpoint reaches the ground, and what
/// is written to the node's endpoint reaches its OUT endpoint.
///
/// One test, because dummy_hcd has one device controller, which one
/// process plays one device on.
#[test]
#[ignore = "needs the kernel's dummy devices: make kernel-dummies-test"]
fn a_usb_device_is_flown_on_dummy_hcd() {
    let gadget = match usb_gadget() {
        Ok(gadget) => std::sync::Arc::new(gadget),
        Err(why) => return tcs_testing::dummy_missing("usb", &why),
    };

    // Read: the device sends its readings, each a transfer of its own,
    // for as long as the test runs; each send waits for tcspecial to take
    // the last.
    let reading = b"spectrum 0042".to_vec();
    {
        let (gadget, reading) = (gadget.clone(), reading.clone());
        std::thread::spawn(
            move || {
                while gadget.send(0x81, &reading).is_ok() {}
            },
        );
    }
    {
        let (sensor, replaced) = as_a_usb_device(
            "serial: kernel-dummies\n                out_endpoint: 0x02",
        );
        let flown = Flown::fly("iio", 40, (&sensor, &replaced, 1));
        let ground = flown.ground_of("sensor");
        let heard = heard_while(&ground, || {}, |datum| !datum.is_empty());
        assert_eq!(uncounted(&heard), reading.as_slice());
    }

    // Written: tcspecial has gone, and let go of the device, so the
    // endpoint is opened here, as tcspecial opens it.
    let config = tcsprotocol::UsbConfig {
        vendor: USB_VENDOR,
        product: USB_PRODUCT,
        serial: Some("kernel-dummies".to_string()),
        in_endpoint: Some(0x81),
        out_endpoint: Some(0x02),
        in_transfer: 512,
    };
    let endpoint =
        tcspecial::node::device::usb::UsbEndpoint::new("device", &config)
            .unwrap_or_else(|e| panic!("the device opens: {e}"));
    let mut writer = endpoint.writer();
    use tcspecial::endpoint::EndpointWritable;
    assert_eq!(writer.write(b"on").expect("the write is taken"), 2);
    let mut taken = [0u8; 64];
    let n = gadget.take(0x02, &mut taken).expect("the device takes it");
    assert_eq!(&taken[..n], b"on");
}
