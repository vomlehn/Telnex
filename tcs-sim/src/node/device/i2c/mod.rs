//! A simulated device on an I2C bus, by way of the kernel's `i2c-stub`
//! dummy device.
//!
//! A bus is the one kind of endpoint the simulator cannot simply be the far
//! end of. A serial line has a pty; a socket has another socket; a device on
//! a bus has to answer an address when a master addresses it, and nothing in
//! user space can. What the kernel offers instead is `i2c-stub`: an adapter
//! whose chips are a bank of registers in memory. Every master on that bus
//! reads and writes the same bank, so the bank is the device -- tcspecial
//! reads what the simulator has written into it.
//!
//! That makes a simulated bus a register rather than a stream, and the
//! difference shows: bytes do not queue. A handler reads whatever is in the
//! register now, so it may read one packet twice or miss one entirely,
//! depending on how its polling falls against the packet interval. Which is
//! also true of a real sensor read over I2C, and is why a device link over a
//! bus is a different thing from one over a line.
//!
//! The stub is a kernel module and loading it needs root, so the simulator does
//! not create the bus: it finds one and says how to make one if there is none.
//! The chips are fixed when the module is loaded, too, which is why the address
//! a tcspecial configuration gives has to be one the stub was loaded with.
//!
//! See [`crate::device`] for the pacing, which is common to every kind.

use std::path::{Path, PathBuf};
use tcsos::fs::File;
use tcsos::sync::atomic::{AtomicBool, Ordering};
use tcsos::sync::Arc;
use tcsos::time::Instant;
// The stub's adapter is found by tcsprotocol's name for it, which judges a
// bus by it, so that the bus tcs-sim simulates on is the one judged a dummy.
use tcsprotocol::node::device::i2c::STUB_ADAPTER;
use tcsprotocol::simulate::{Judged, Verdict};

use crate::device::{
    a_packet, could_not_simulate, lateness, make_the_path_lead_to,
    send_in_segments, wait_out_packet, wait_while_running, DeviceConfig,
    DeviceStats, Pacing, Produce,
};

/// Where the kernel lists its I2C adapters.
///
/// A constant so that a test can look at a tree of its own: the scan is the
/// part of this that can be tested without the module loaded.
const I2C_ADAPTERS: &str = "/sys/bus/i2c/devices";

/// The most bytes one SMBus block transfer carries, so the most a segment of a
/// packet can be on this kind of endpoint.
pub(crate) const I2C_SMBUS_BLOCK_MAX: usize = tcsos::linux::i2c::BLOCK_MAX;

/// The register the device's data goes into: the same one tcspecial reads.
const DATA_REGISTER: u8 = 0;

/// One SMBus block, as the kernel holds it.
struct SmbusData {
    /// Its length, then its data.
    block: [u8; I2C_SMBUS_BLOCK_MAX + 2],
}

/// A stub bus, with the configured path leading to it and one chip addressed.
struct SimulatedBus {
    bus: File,
    /// The path a handler was told to open, which is a link to the stub.
    named: PathBuf,
    /// Whether the link is this device's to remove.
    linked: bool,
}

impl SimulatedBus {
    /// Finds a stub bus, points the configured path at it, addresses the
    /// chip and proves the chip answers.
    ///
    /// # Arguments
    ///
    /// * `what`    - The device's name, so that what the simulation says of
    ///               itself says which device it belongs to.
    /// * `path`    - The bus a handler was told to open; the stub itself
    ///               needs no link.
    /// * `address` - The chip's address on the bus.
    ///
    /// # Returns
    ///
    /// The bus, open and addressed to the chip.
    ///
    /// # Errors
    ///
    /// A message saying what to do if no stub is loaded, the path cannot be
    /// made to lead to it, it cannot be opened, or it has no chip at
    /// `address`.
    fn open(what: &str, path: &str, address: u16) -> Result<Self, String> {
        let stub = find_stub(Path::new(I2C_ADAPTERS))?;
        let named = PathBuf::from(path);

        // A tcspecial configuration may name the stub itself, in which case
        // there is nothing to link: the handler and the simulator open the same
        // node.
        let linked = named != Path::new(&stub);
        if linked {
            make_the_path_lead_to(&named, &stub)?;
        }

        let bus = File::options().read(true).write(true).open(&stub).map_err(
            |e| {
                format!(
                    "{stub} cannot be opened: {e}. A stub bus belongs to root \
                     unless something has been done about it -- a udev rule, \
                     or a group"
                )
            },
        )?;

        tcsos::linux::i2c::set_address(&bus, address).map_err(|e| {
            format!("{stub} would not take the address {address:#04X}: {e}")
        })?;

        let simulated = Self { bus, named, linked };

        // The stub's chips are fixed when the module is loaded, so an address
        // nobody asked it for answers nothing. Found out here, by writing to
        // it, rather than left for the handler to discover as silence.
        simulated.prove_a_chip_answers(&stub, address)?;

        eprintln!(
            "{what}: a simulated I2C device at {address:#04X} on {stub}{}",
            if simulated.linked {
                format!(", reached as {}", simulated.named.display())
            } else {
                String::new()
            }
        );

        Ok(simulated)
    }

    /// Writes one byte to the data register and requires it to be taken.
    ///
    /// `ENXIO` here means the stub has no chip at this address: it was loaded
    /// with others, or with none. The remedy is in the message, because
    /// "no such device or address" on a bus that is plainly there explains
    /// nothing by itself.
    ///
    /// # Arguments
    ///
    /// * `stub`    - The stub's device node, for the message.
    /// * `address` - The chip's address, for the message.
    ///
    /// # Errors
    ///
    /// A message giving the `modprobe` that loads the stub with this chip, if
    /// the write is refused.
    fn prove_a_chip_answers(
        &self,
        stub: &str,
        address: u16,
    ) -> Result<(), String> {
        let mut bytes = SmbusData {
            block: [0u8; I2C_SMBUS_BLOCK_MAX + 2],
        };
        bytes.block[0] = 1;

        if let Err(e) = block_write(&self.bus, &mut bytes) {
            return Err(format!(
                "{stub} has no chip at {address:#04X} ({e}): the stub's chips \
                 are fixed when it is loaded, so load it with this one -- sudo \
                 modprobe i2c-stub chip_addr={address:#04X}"
            ));
        }
        Ok(())
    }
}

impl Drop for SimulatedBus {
    /// Take the link away, as the serial line does. The bus itself is the
    /// kernel's and stays.
    fn drop(&mut self) {
        if self.linked && tcsos::fs::is_symlink(&self.named) {
            let _ = tcsos::fs::remove_file(&self.named);
        }
    }
}

/// Finds the stub adapter's device node, or says how to make one.
///
/// Found by name rather than by number: the kernel numbers adapters as it
/// finds them, so the stub is `/dev/i2c-13` on one machine and `/dev/i2c-3`
/// on the next, and a tcspecial configuration cannot know which.
///
/// # Arguments
///
/// * `adapters` - Where the kernel lists its I2C adapters, each a directory
///                with a `name` file; given so that a test can hand over a
///                tree of its own.
///
/// # Returns
///
/// The lowest-numbered stub's node, such as `/dev/i2c-13`.
///
/// # Errors
///
/// A message if `adapters` cannot be read, or saying how to load the stub
/// if none is there.
fn find_stub(adapters: &Path) -> Result<String, String> {
    let entries = tcsos::fs::read_dir(adapters)
        .map_err(|e| format!("{} cannot be read: {e}", adapters.display()))?;

    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let number = match name
            .strip_prefix("i2c-")
            .and_then(|n| n.parse::<u32>().ok())
        {
            Some(number) => number,
            None => continue,
        };
        let said = match tcsos::fs::read_to_string(entry.path().join("name")) {
            Ok(said) => said,
            Err(_) => continue,
        };
        if said.trim() == STUB_ADAPTER {
            found.push((number, name));
        }
    }

    // By number rather than by spelling, so that i2c-4 comes before i2c-11.
    found.sort();
    match found.first() {
        Some((_, adapter)) => Ok(format!("/dev/{adapter}")),
        None => {
            Err("no I2C stub bus is loaded, so there is no dummy device to \
             simulate a device on: sudo modprobe i2c-stub chip_addr=0x48, with \
             the address the tcspecial configuration gives"
                .to_string())
        }
    }
}

/// Judges again an I2C device tcs-sim is to simulate whose path has nothing
/// at it: where a stub bus is loaded, it is a dummy device, because tcs-sim
/// makes the path a link to the stub as it opens it -- see
/// [`SimulatedBus::open`] -- so a configuration may name a path such as
/// /tmp/tcs-battery-i2c and need not name the stub's own number, which
/// differs from host to host. Where none is loaded the judgement stands, and
/// the device is refused, saying how to make one.
///
/// tcs-sim's and not the rule's in `tcsprotocol::simulate`, which tcspecial
/// uses too: only tcs-sim makes the link, so for tcspecial a path with
/// nothing at it stays neither simulated nor real.
///
/// # Arguments
///
/// * `node_type` - The device's node type.
/// * `simulate`  - Its `simulate` in the simulator file, if it is named.
/// * `found`     - What was found at its endpoint.
/// * `adapters`  - Where the kernel lists its I2C adapters.
///
/// # Returns
///
/// The judgement, a dummy device where tcs-sim will make the path lead to a
/// stub, and `found` unchanged otherwise.
pub(crate) fn as_linked_to_a_stub(
    node_type: &str,
    simulate: Option<bool>,
    found: Judged,
    adapters: &Path,
) -> Judged {
    if node_type != "i2c"
        || simulate != Some(true)
        || found.verdict != Verdict::Absent
    {
        return found;
    }
    match find_stub(adapters) {
        Ok(stub) => Judged::dummy(
            format!(
                "{}, which tcs-sim makes lead to the i2c-stub's adapter, \
                 {stub}",
                found.found
            ),
            found.attribute,
            found.to_simulate,
        ),
        Err(_) => found,
    }
}

/// Judges again an I2C device tcs-sim is to simulate whose path has nothing
/// at it, against the adapters this host has: see [`as_linked_to_a_stub`].
///
/// # Arguments
///
/// * `node_type` - The device's node type.
/// * `simulate`  - Its `simulate` in the simulator file, if it is named.
/// * `found`     - What was found at its endpoint.
///
/// # Returns
///
/// The judgement.
pub(crate) fn linked_to_a_stub(
    node_type: &str,
    simulate: Option<bool>,
    found: Judged,
) -> Judged {
    as_linked_to_a_stub(node_type, simulate, found, Path::new(I2C_ADAPTERS))
}

/// Makes one SMBus block write to the data register.
///
/// # Arguments
///
/// * `bus`   - The bus, addressed to the chip.
/// * `bytes` - The block: its first byte the length, then the data.
///
/// # Errors
///
/// The system's error if the transfer fails.
fn block_write(bus: &File, bytes: &mut SmbusData) -> std::io::Result<()> {
    tcsos::linux::i2c::transfer_block(
        bus,
        true,
        DATA_REGISTER,
        &mut bytes.block,
    )
}

/// Makes one SMBus block read of the data register's bank: what is in it
/// now, `I2C_SMBUS_BLOCK_MAX` bytes of it.
///
/// # Arguments
///
/// * `bus`   - The bus, addressed to the chip.
/// * `bytes` - Filled with the block: its first byte the length, then the
///             data.
///
/// # Errors
///
/// The system's error if the transfer fails.
fn block_read(bus: &File, bytes: &mut SmbusData) -> std::io::Result<()> {
    bytes.block[0] = I2C_SMBUS_BLOCK_MAX as u8;
    tcsos::linux::i2c::transfer_block(
        bus,
        false,
        DATA_REGISTER,
        &mut bytes.block,
    )
}

/// What the bank holds, as last looked at, so that what the vehicle writes to
/// it can be told from what this end wrote.
///
/// The bank has no direction -- both masters read and write the same bytes --
/// so a write of the vehicle's is a change this end did not make: looked for
/// at the start of each pass, against what the bank held after this end's own
/// last write. A read of the vehicle's changes nothing and cannot be seen.
struct Watched {
    held: SmbusData,
    known: bool,
}

impl Watched {
    /// Starts watching a bank not yet looked at.
    ///
    /// # Returns
    ///
    /// The watch, knowing nothing of the bank.
    fn new() -> Watched {
        Watched {
            held: SmbusData {
                block: [0u8; I2C_SMBUS_BLOCK_MAX + 2],
            },
            known: false,
        }
    }

    /// Looks at the bank: what it holds now, and whether that is a change
    /// this end did not make.
    ///
    /// # Arguments
    ///
    /// * `fd` - The bus, addressed to the chip.
    ///
    /// # Returns
    ///
    /// What the bank holds, if it changed since this end last looked or
    /// wrote; `None` if it did not, on the first look, or if it cannot be
    /// read.
    fn changed(&mut self, fd: &File) -> Option<SmbusData> {
        let mut now = SmbusData {
            block: [0u8; I2C_SMBUS_BLOCK_MAX + 2],
        };
        block_read(fd, &mut now).ok()?;
        let changed = self.known && now.block[1..] != self.held.block[1..];
        self.held.block = now.block;
        self.known = true;
        changed.then_some(now)
    }

    /// What this end just wrote, which is not the vehicle's.
    fn after_our_write(&mut self, fd: &File) {
        self.known = block_read(fd, &mut self.held).is_ok();
    }
}

/// Writes one register into the stub's bank, by the transfer tcspecial
/// will read it with: a byte, a word, or a block of three or more. The stub
/// keeps a word and a byte at one register apart, so the transfer is the
/// part's register size and nothing else.
///
/// # Arguments
///
/// * `bus`      - The bus, addressed to the chip.
/// * `register` - The register.
/// * `value`    - Its bytes, in the order the chip sends them.
///
/// # Errors
///
/// The system's error if the transfer fails.
fn put_register(bus: &File, register: u8, value: &[u8]) -> std::io::Result<()> {
    match value {
        [byte] => tcsos::linux::i2c::write_byte(bus, register, *byte),
        [first, second] => {
            tcsos::linux::i2c::write_word(bus, register, [*first, *second])
        }
        block => {
            tcsos::linux::i2c::write_block(bus, register, block).map(|_| ())
        }
    }
}

/// Reads one register back from the stub's bank, by the transfer its size
/// needs: see [`put_register`].
///
/// # Arguments
///
/// * `bus`      - The bus, addressed to the chip.
/// * `register` - The register.
/// * `into`     - Where its bytes go, as many as it is.
///
/// # Errors
///
/// The system's error if the transfer fails.
fn get_register(
    bus: &File,
    register: u8,
    into: &mut [u8],
) -> std::io::Result<()> {
    match into.len() {
        1 => into[0] = tcsos::linux::i2c::read_byte(bus, register)?,
        2 => {
            into.copy_from_slice(&tcsos::linux::i2c::read_word(bus, register)?)
        }
        _ => {
            tcsos::linux::i2c::read_block(bus, register, into)?;
        }
    }
    Ok(())
}

/// Simulates a register-mapped device as its part, through the stub.
///
/// At each step, a packet interval apart: what the vehicle wrote to the
/// writable registers since the last is read back and applied to the
/// model, the model is brought up to the moment from the terminals it
/// measures, and every register is written into the bank -- which puts back
/// any read-only one the vehicle wrote, as the part would never have let it
/// change. So a write is late by at most one step. The stub records no
/// reads and no writes, only what its registers hold, so what depends on
/// either -- a flag that clears when read, a write of a value already
/// there -- cannot be seen, and is said when the chip starts.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `bus`     - The bus, addressed to the chip.
/// * `sim`     - What it is as a chip.
/// * `running` - Cleared to stop it.
/// * `stats`   - Where it counts the writes it sees and the steps it makes.
fn run_chip(
    config: &DeviceConfig,
    bus: &File,
    sim: &tcsprotocol::sim_config::ChipSim,
    running: &AtomicBool,
    stats: &tcsos::sync::Mutex<DeviceStats>,
) {
    let Some(mut chip) = crate::node::chip::Chip::of(sim) else {
        could_not_simulate(
            config,
            format!(
                "tcs-sim has no model of the {} {}",
                sim.part.manufacturer, sim.part.part
            ),
        );
        return;
    };
    let Some(attachment) = config.attachment.as_ref() else {
        could_not_simulate(config, "it measures nothing".to_string());
        return;
    };
    eprintln!(
        "{}: simulated as the {} {} through the i2c-stub, which records no \
         reads: its conversion-ready flag stays set from one conversion to \
         the next, and a triggered mode converts once when it is chosen",
        config.name, sim.part.manufacturer, sim.part.part
    );
    let registers = chip.registers();
    // What this end last put in each register, which a change the vehicle
    // made is told from; and the measurements, written into each step.
    let mut held: Vec<Vec<u8>> = registers
        .iter()
        .map(|r| vec![0u8; usize::from(r.bytes)])
        .collect();
    let mut back = [0u8; tcsos::linux::i2c::BLOCK_MAX];
    // What a panel is shown of a write and of a step, made big enough here
    // for the largest, so that the loop allocates nothing.
    let mut came = Vec::with_capacity(tcsos::linux::i2c::BLOCK_MAX + 1);
    let mut shown: Vec<u8> =
        Vec::with_capacity(held.iter().map(Vec::len).sum());
    let mut measured = Vec::new();
    let mut first = true;

    while running.load(Ordering::SeqCst) {
        let pacing = Pacing::read(config);
        let seconds = attachment.world().seconds(Instant::now());

        // What the vehicle wrote, applied to the model.
        if !first {
            for (register, held) in registers.iter().zip(&held) {
                if !register.writable {
                    continue;
                }
                let got = &mut back[..held.len()];
                if get_register(bus, register.number, got).is_err() {
                    continue;
                }
                if got != held.as_slice() {
                    chip.write(register.number, got, seconds);
                    came.clear();
                    came.push(register.number);
                    came.extend_from_slice(got);
                    let mut guard = stats.lock().unwrap();
                    guard.a_packet_has_come(&came);
                    guard.bytes_recv += came.len() as u64;
                }
            }
        }

        // A disabled chip is one unpowered: its registers stay as they are.
        if pacing.sending {
            if let Some(at) = attachment.measured(&mut measured) {
                chip.step(&measured, at);
            }
        }

        // Every register into the bank, read-only ones put back.
        let mut wrote = 0;
        for (register, held) in registers.iter().zip(held.iter_mut()) {
            let value = &mut back[..held.len()];
            if !chip.read(register.number, value) {
                continue;
            }
            if put_register(bus, register.number, value).is_ok() {
                held.copy_from_slice(value);
                wrote += value.len();
            }
        }
        if pacing.sending || first {
            shown.clear();
            for value in &held {
                shown.extend_from_slice(value);
            }
            let mut guard = stats.lock().unwrap();
            guard.a_packet_has_gone(&shown);
            guard.bytes_sent += wrote as u64;
        }
        first = false;
        wait_while_running(pacing.packet_interval, running);
    }
}

/// Runs a simulated device on an I2C bus.
///
/// As every other kind: a packet every packet interval, in segments, from
/// Start until Stop. A segment here is one SMBus block transfer into the
/// chip's register bank, so no segment can exceed
/// [`I2C_SMBUS_BLOCK_MAX`] and the segment size is capped at it rather than
/// refused -- a packet size is a property of the device, and a bus that
/// carries thirty-two bytes at a time is a property of SMBus.
///
/// # Arguments
///
/// * `config`  - The device's configuration.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
pub fn run_i2c_node(
    config: DeviceConfig,
    running: Arc<AtomicBool>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let bus = match SimulatedBus::open(
        &config.name,
        &config.address,
        config.bus_address,
    ) {
        Ok(bus) => bus,
        Err(e) => {
            could_not_simulate(
                &config,
                format!("failed to simulate an I2C device: {}", e),
            );
            return;
        }
    };
    // The stub's chip found and its bank loaded.
    config.standing.made();

    // A register-mapped device is simulated as its part.
    if let Some(sim) = &config.chip {
        run_chip(&config, &bus.bus, sim, &running, &stats);
        return;
    }

    let mut rng = rand::thread_rng();
    // Packets that have gone, which the faults that are counted rather than
    // random ask about.
    let mut sent = 0u64;
    let fd = &bus.bus;
    let mut watched = Watched::new();

    while running.load(Ordering::SeqCst) {
        let started = Instant::now();
        let pacing = Pacing::read(&config);

        // What the vehicle wrote to the bank since this end last looked -- an
        // init, a trigger, a decision -- counted as received, as every other
        // simulated device counts what arrives. What this end wrote itself is
        // not counted: see `Watched`.
        if let Some(now) = watched.changed(fd) {
            let bytes = &now.block[1..];
            let mut guard = stats.lock().unwrap();
            guard.a_packet_has_come(bytes);
            guard.bytes_recv += bytes.len() as u64;
        }

        if pacing.a_packet_is_due(config.triggered, 0) {
            let late = lateness(&config, &mut rng);
            let packet = match a_packet(&config, &pacing, sent, &mut rng) {
                Produce::Send(packet) => packet,
                // Dropped, or gone quiet: nothing goes, and nothing
                // is counted, because nothing moved.
                Produce::Nothing => Vec::new(),
            };
            let segment_size = match pacing.segment_size {
                0 => I2C_SMBUS_BLOCK_MAX,
                asked => asked.min(I2C_SMBUS_BLOCK_MAX),
            };

            // However late this one is being made, before it goes.
            wait_while_running(late, &running);
            let (bytes, whole) = send_in_segments(
                &packet,
                segment_size,
                pacing.segment_interval,
                &running,
                &mut |segment| {
                    let mut bytes = SmbusData {
                        block: [0u8; I2C_SMBUS_BLOCK_MAX + 2],
                    };
                    bytes.block[0] = segment.len() as u8;
                    bytes.block[1..=segment.len()].copy_from_slice(segment);
                    block_write(fd, &mut bytes).map(|()| segment.len())
                },
            );

            if bytes > 0 {
                let mut guard = stats.lock().unwrap();
                guard.bytes_sent += bytes;
                if whole {
                    guard.a_packet_has_gone(&packet);
                    sent += 1;
                }
            }
            watched.after_our_write(fd);
        }

        wait_out_packet(&pacing, started, &running);
    }

    // The link goes with the device; see SimulatedBus::drop.
    drop(bus);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes a tree of adapters as the kernel lays them out, for the part of
    /// this that can be tested without the module loaded.
    ///
    /// # Arguments
    ///
    /// * `named` - Each adapter's directory name and what its `name` file
    ///             holds.
    ///
    /// # Returns
    ///
    /// The temporary directory holding them, removed when dropped.
    ///
    /// # Panics
    ///
    /// If the tree cannot be made.
    fn adapters(named: &[(&str, &str)]) -> tempfile::TempDir {
        let root = tempfile::tempdir().expect("a directory");
        for (adapter, name) in named {
            let dir = root.path().join(adapter);
            tcsos::fs::create_dir(&dir).expect("an adapter");
            tcsos::fs::write(dir.join("name"), name).expect("its name");
        }
        root
    }

    /// The stub is found by name, because its number is whatever the kernel
    /// gave it and a tcspecial configuration cannot know that.
    #[test]
    fn the_stub_is_found_by_name_among_the_real_adapters() {
        let root = adapters(&[
            ("i2c-0", "Synopsys DesignWare I2C adapter"),
            ("i2c-7", STUB_ADAPTER),
            ("i2c-9", "i915 gmbus tc5"),
        ]);

        assert_eq!(
            find_stub(root.path()).expect("the stub is there"),
            "/dev/i2c-7"
        );
    }

    /// With no stub loaded, the refusal is the command that loads one. A
    /// module nobody has loaded is the ordinary case, not a fault.
    /// tcs-helpers' bin/mki2c, a shell script and so unable to use the
    /// constant, finds the stub it loaded by the same adapter name tcs-sim
    /// and tcsprotocol use: a stub the script made and tcs-sim did not
    /// recognise would be worse than none.
    #[test]
    fn mki2c_finds_the_stub_by_the_same_name() {
        let script = tcs_testing::tcs_helpers().join("bin/mki2c");
        let text = tcsos::fs::read_to_string(&script).unwrap_or_else(|error| {
            panic!(
                "could not read {}: {error}. It is in tcs-helpers 0.21.0 \
                     and later: bring the checkout up to date",
                script.display()
            )
        });
        let said = format!("stub_name=\"{STUB_ADAPTER}\"");
        assert_eq!(
            text.matches(&said).count(),
            1,
            "tcs-helpers' bin/mki2c should set {said}, as \
             tcsprotocol::node::device::i2c::STUB_ADAPTER says"
        );
    }

    /// A simulated I2C device whose path has nothing at it yet is a dummy
    /// device where a stub is loaded, since tcs-sim makes the path lead to
    /// it, and so is not refused; with no stub, or not simulated, or of
    /// another type, nothing at the path is judged as it was.
    #[test]
    fn a_path_with_nothing_at_it_is_linked_to_a_loaded_stub() {
        use tcsprotocol::simulate::disagreement;
        let absent = || {
            Judged::absent(
                "nothing is at /tmp/tcs-battery-i2c".into(),
                "path",
                "fix it",
            )
        };
        let stub =
            adapters(&[("i2c-3", "i915 gmbus"), ("i2c-22", STUB_ADAPTER)]);
        let none = adapters(&[("i2c-3", "i915 gmbus")]);

        let judged =
            as_linked_to_a_stub("i2c", Some(true), absent(), stub.path());
        assert!(judged.is_dummy(), "{}", judged.found);
        assert!(
            judged.found.ends_with("adapter, /dev/i2c-22"),
            "{}",
            judged.found
        );
        assert_eq!(disagreement("monitor", "i2c", Some(true), &judged), None);

        let judged =
            as_linked_to_a_stub("i2c", Some(true), absent(), none.path());
        assert_eq!(judged.verdict, Verdict::Absent);
        assert!(disagreement("monitor", "i2c", Some(true), &judged).is_some());

        for (node_type, simulate) in
            [("i2c", Some(false)), ("i2c", None), ("gpio_in", Some(true))]
        {
            let judged =
                as_linked_to_a_stub(node_type, simulate, absent(), stub.path());
            assert_eq!(judged.verdict, Verdict::Absent, "{node_type}");
        }
    }

    #[test]
    fn with_no_stub_the_refusal_says_how_to_make_one() {
        let root = adapters(&[("i2c-0", "Synopsys DesignWare I2C adapter")]);

        let e = match find_stub(root.path()) {
            Ok(found) => {
                panic!("a real adapter was taken for the stub: {found}")
            }
            Err(e) => e,
        };
        assert!(
            e.contains("modprobe i2c-stub"),
            "the refusal does not say how to make a stub: {e}"
        );
    }

    /// The scan works on the machine it is running on, whichever answer that
    /// machine has.
    ///
    /// There is no test here of a bus carrying data, and there cannot be
    /// without a stub loaded and a node somebody may open: the module needs
    /// root to load, and its node belongs to root until a udev rule or a group
    /// says otherwise. What can be required of any machine is that the scan
    /// reads the real adapters and comes back with either a stub to use or the
    /// command that makes one -- never with something unusable.
    #[test]
    fn the_real_adapters_give_a_stub_or_say_how_to_make_one() {
        match find_stub(Path::new(I2C_ADAPTERS)) {
            Ok(stub) => assert!(
                stub.starts_with("/dev/i2c-"),
                "the stub was found at {stub}, which is not a bus node"
            ),
            Err(e) => assert!(
                e.contains("modprobe i2c-stub"),
                "no stub, and no word on how to make one: {e}"
            ),
        }
    }

    /// Several stubs is not a thing the kernel usually offers, but if it did,
    /// the lowest-numbered one is chosen -- by number, so that i2c-4 comes
    /// before i2c-11, which it does not by spelling.
    #[test]
    fn the_lowest_numbered_stub_is_chosen() {
        let root =
            adapters(&[("i2c-11", STUB_ADAPTER), ("i2c-4", STUB_ADAPTER)]);
        assert_eq!(find_stub(root.path()).expect("a stub"), "/dev/i2c-4");
    }
}
