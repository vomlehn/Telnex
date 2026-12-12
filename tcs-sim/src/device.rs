//! Simulated devices: what one is, and the pace it keeps.
//!
//! A simulated device plays the hardware at the far end of a data handler's
//! device endpoint. What it does is the same whatever that
//! endpoint is -- produce a packet every packet interval, in segments of its
//! own, from Start until Stop -- and this module holds that: the
//! configuration, the statistics, the thread, and the pacing.
//!
//! How the bytes actually leave depends on the endpoint, and each kind has a
//! file of its own:
//!
//! * [`crate::node::device::network::tcp`] -- a stream the handler connects to
//! * [`crate::node::device::network::udp`] -- datagrams sent to where the
//!   handler waits
//! * [`crate::node::device::device_file`] -- a device file, which produces
//!   rather than sends
//! * [`crate::node::device::serial`] -- a line, which is a pty the configured
//!   path leads to
//! * [`crate::node::device::i2c`] -- a device on a bus, which is a chip of the
//!   kernel's `i2c-stub`
//! * [`crate::node::device::spi`] -- a peripheral, which is a pty again: the
//!   bytes of one, and none of its clocking
//! * [`crate::node::device::network::unix`] -- a Unix-domain socket of either
//!   flavour, which the simulator simply is

#[cfg(target_os = "linux")]
use std::path::Path;
#[cfg(target_os = "linux")]
use tcsos::fs::symlink;
use tcsos::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tcsos::sync::Arc;
use tcsos::thread::{self, JoinHandle};
use tcsos::time::{Duration, Instant};

use rand::Rng;
use tcsprotocol::DHSample;

use tcsprotocol::Faults;

/// Device configuration
#[derive(Clone)]
pub struct DeviceConfig {
    /// The device's name, as the tcspecial configuration gives it.
    ///
    /// Carried so that everything a device says of itself says which device
    /// it is. A run of four devices whose messages said only "the device is
    /// hanging up" left the reader to work out which one from the order they
    /// came in.
    pub name: String,
    pub protocol: DeviceProtocol,
    /// Where the device is, in the terms its kind is located by: a host for
    /// a network device, a path for every other kind.
    pub address: String,
    /// The port, for a network device; zero for the kinds that have none.
    pub port: u16,
    /// The address of the device on its bus, for an I2C device; zero for the
    /// kinds that are not on one. Not the `port`, which a bus has not, and
    /// not the `address`, which for a bus is the bus itself.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub bus_address: u16,
    /// What a CAN device is on and what identifies it: the interface is the
    /// `address` above, and this is the identifier its frames carry. Zero for
    /// every other kind, no CAN frame being identified by nothing.
    ///
    /// Apart from `bus_address` because a CAN identifier is twenty-nine bits
    /// where an I2C address is ten, and because the two are compared against
    /// different things. See [`crate::node::device::can`].
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub can_id: u32,
    /// Whether a CAN device's frames are CAN FD, which decides how much one
    /// carries.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub can_fd: bool,
    /// Which lines a GPIO device moves, and empty for every other kind.
    ///
    /// Not bytes and not a size: what a simulated set of discretes produces
    /// is an edge on each of these every interval. See
    /// [`crate::node::device::gpio`].
    pub gpio_lines: Vec<u32>,
    /// Whether this device answers requests rather than sending on its own.
    ///
    /// From the device configuration, not the simulator's: which kind of
    /// device a device is, is a property of the device. A triggered one
    /// sends one packet for each trigger it is sent, and nothing otherwise.
    pub triggered: bool,
    /// What this device is asked to do wrong; see [`Faults`].
    pub faults: Faults,
    /// The socket this device binds for itself, where the simulator file
    /// states one: a host and a port for a UDP device, a path for a Unix
    /// datagram one.
    ///
    /// The other end of the link from `address` and `port`, which are the
    /// handler's. Only the datagram kinds have one to bind: a stream device
    /// is the end that waits, so it binds the handler's address. `None` is
    /// any interface and a port the system chooses, which is what every
    /// simulator file asked for before this could be stated.
    pub own_address: Option<String>,
    pub own_port: Option<u16>,
    pub packet_size: Arc<AtomicU32>,
    pub segment_size: Arc<AtomicU32>,
    /// How often a packet goes, and how often the segments of one do, in
    /// milliseconds.
    ///
    /// Counts rather than lengths of time because they are shared and
    /// changed while the simulator runs -- a panel may retime a device --
    /// and an atomic holds a number. They become lengths of time in one
    /// place, [`Pacing::read`], which is what the waiting is done with.
    /// What this device is to the physical model's world, where it is
    /// joined to it.
    ///
    /// `None` for every device that is not, which is every device in every
    /// simulator file that names no model: such a device sends bytes from
    /// a random number generator, which is what this simulator did for
    /// everything before there was a world to read.
    pub attachment: Option<crate::node::physical::Attachment>,
    /// What it needs of the world to work, where it states anything: see
    /// `crate::node::physical::depends`. None for every other device.
    pub depends: Option<Arc<crate::node::physical::depends::Dependence>>,
    /// What it is as a chip, for a register-mapped device simulated as
    /// its part: see `crate::node::chip`. None for every other device.
    pub chip: Option<tcsprotocol::sim_config::ChipSim>,
    /// The thermostats this sensor reports to, where the simulator stands
    /// in for the vehicle's: every reading it sends goes to each as it
    /// leaves. None for every other device, and for every device of a run
    /// with tcspecial's own thermostats.
    pub thermostats: Vec<Arc<crate::node::vehicle::thermostat::Thermostat>>,
    pub packet_interval_ms: Arc<AtomicU32>,
    pub segment_interval_ms: Arc<AtomicU32>,
    /// Whether this device sends: its panel's button.
    ///
    /// Apart from whether it is running, which it is from the moment tcs-sim
    /// starts: its simulation is made as tcs-sim starts and kept until it
    /// stops, so that tcspecial finds it whatever the panel says, and the
    /// button decides only whether anything goes over it. See
    /// [`Pacing::a_packet_is_due`].
    pub sending: Arc<AtomicBool>,
    /// Whether its simulation has been made, which the readiness socket says:
    /// see [`crate::ready`].
    pub standing: Arc<crate::ready::Standing>,
    /// Whether the device is only driven, so that its simulation sends nothing
    /// and watches what arrives: see `tcsprotocol::DHConfig::driven`.
    pub driven: bool,
}

/// Runs the thread of a device of its configuration's kind, which makes
/// its simulation and then runs it until `running` is cleared.
///
/// # Arguments
///
/// * `config`  - The device's configuration, which says its kind.
/// * `running` - Cleared to stop it.
/// * `stats`   - Where it counts what it sends and receives.
fn run_kind(
    config: DeviceConfig,
    running: Arc<AtomicBool>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    match config.protocol {
        DeviceProtocol::Tcp => crate::node::device::network::tcp::run_tcp_node(
            config, running, stats,
        ),
        DeviceProtocol::Udp => crate::node::device::network::udp::run_udp_node(
            config, running, stats,
        ),
        DeviceProtocol::DeviceFile => {
            crate::node::device::device_file::run_device_file_node(
                config, running, stats,
            )
        }
        DeviceProtocol::Serial => {
            crate::node::device::serial::run_serial_node(config, running, stats)
        }
        DeviceProtocol::I2c => {
            crate::node::device::i2c::run_i2c_node(config, running, stats)
        }
        DeviceProtocol::Spi => {
            crate::node::device::spi::run_spi_node(config, running, stats)
        }
        DeviceProtocol::Can => {
            crate::node::device::can::run_can_node(config, running, stats)
        }
        DeviceProtocol::Iio => {
            crate::node::device::iio::run_iio_node(config, running, stats)
        }
        DeviceProtocol::Rpmsg => {
            crate::node::device::rpmsg::run_rpmsg_node(config, running, stats)
        }
        DeviceProtocol::Gpio => {
            crate::node::device::gpio::run_gpio_node(config, running, stats)
        }
        DeviceProtocol::GpioUdp => {
            crate::node::device::gpio::run_gpio_udp_node(config, running, stats)
        }
        DeviceProtocol::UnixStream => {
            crate::node::device::network::unix::run_unix_stream_node(
                config, running, stats,
            )
        }
        DeviceProtocol::UnixDgram => {
            crate::node::device::network::unix::run_unix_dgram_node(
                config, running, stats,
            )
        }
    }
}

/// Say that `config`'s device could not be simulated, and why: on stderr, as
/// everything a device says of itself is, and on the readiness socket, so that
/// a harness waiting for it is told rather than left to give up.
pub(crate) fn could_not_simulate(config: &DeviceConfig, why: String) {
    let said = format!("{}: {why}", config.name);
    eprintln!("{said}");
    config.standing.failed(&said);
}

/// Device protocol type
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceProtocol {
    /// Discrete lines tcs-sim answers for over UDP, at their node's
    /// `sim_address`, with no chip: see [`crate::node::device::gpio`].
    GpioUdp,
    Tcp,
    Udp,
    DeviceFile,
    /// A serial line, which the simulator simulates with a pty: see
    /// [`crate::node::device::serial`].
    Serial,
    /// A device on an I2C bus, which the simulator simulates on the kernel's
    /// dummy bus, `i2c-stub`: see [`crate::node::device::i2c`].
    I2c,
    /// A SPI peripheral, which the simulator simulates with a pty -- the
    /// bytes but not the clocking, there being nothing that emulates a
    /// peripheral: see [`crate::node::device::spi`].
    Spi,
    /// A Unix-domain stream, which the simulator listens at: see
    /// [`crate::node::device::network::unix`].
    UnixStream,
    /// A Unix-domain datagram socket, which the simulator sends to from a path
    /// of its own: see [`crate::node::device::network::unix`].
    UnixDgram,
    /// A device on a CAN bus, which the simulator joins as another member of
    /// the same bus: see [`crate::node::device::can`].
    Can,
    /// A sensor's sample buffer, which the simulator simulates with a pty --
    /// the samples but not the sysfs around them: see
    /// [`crate::node::device::iio`]. Experimental.
    Iio,
    /// An rpmsg channel to another core, which the simulator simulates with a
    /// pty: see [`crate::node::device::rpmsg`]. Experimental.
    Rpmsg,
    /// A set of discrete lines, which the simulator moves through the
    /// kernel's gpio-sim: see [`crate::node::device::gpio`].
    Gpio,
}

/// Statistics for a device
#[derive(Default)]
pub struct DeviceStats {
    pub packets_sent: u64,
    pub packets_recv: u64,
    pub bytes_sent: u64,
    pub bytes_recv: u64,
    /// The last whole packet each way: when it moved and the head of it.
    ///
    /// The same sample tcspecial keeps for a handler and answers
    /// QUERY_DH_SAMPLE with, so the panel at this end of a link and the panel
    /// at the other end show the one transfer the same way. Empty until
    /// something has moved: a device that has sent nothing has no time to
    /// show, which is a different thing from having sent something at
    /// midnight.
    pub last_sent: DHSample,
    pub last_recv: DHSample,
    /// Told of each packet counted: what a test waits on, in
    /// [`SimulatedDevice::within`].
    #[cfg(test)]
    pub(crate) moved: Arc<tcsos::sync::Condvar>,
}

impl DeviceStats {
    /// A whole packet has gone, now, and this is what it was.
    ///
    /// Counted, timed and sampled in one call so the three cannot come apart:
    /// a count that moved without the time moving would have a panel showing
    /// traffic at a time it had stopped, which is worse than showing neither.
    ///
    /// # Arguments
    ///
    /// * `packet` - The whole packet, whose head is kept as the sample.
    pub fn a_packet_has_gone(&mut self, packet: &[u8]) {
        self.packets_sent += 1;
        self.last_sent.record(packet);
        #[cfg(test)]
        self.moved.notify_all();
    }

    /// A whole packet has arrived, now, and this is what it was.
    ///
    /// # Arguments
    ///
    /// * `packet` - The whole packet, whose head is kept as the sample.
    pub fn a_packet_has_come(&mut self, packet: &[u8]) {
        self.packets_recv += 1;
        self.last_recv.record(packet);
        #[cfg(test)]
        self.moved.notify_all();
    }
}

/// Simulated device
pub struct SimulatedDevice {
    config: DeviceConfig,
    running: Arc<AtomicBool>,
    thread_handle: Option<JoinHandle<()>>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
}

impl SimulatedDevice {
    /// Creates a simulated device, not yet started.
    ///
    /// # Arguments
    ///
    /// * `config` - Its configuration.
    ///
    /// # Returns
    ///
    /// The device, with no traffic counted.
    pub fn new(config: DeviceConfig) -> Self {
        Self {
            config,
            running: Arc::new(AtomicBool::new(false)),
            thread_handle: None,
            stats: Arc::new(tcsos::sync::Mutex::new(DeviceStats::default())),
        }
    }

    /// Starts the device's thread, which makes its simulation and runs it.
    /// A thread that ends while still meant to be running marks the
    /// device's standing failed.
    ///
    /// # Errors
    ///
    /// `"Already running"` if it has been started and not stopped.
    pub fn start(&mut self) -> Result<(), String> {
        if self.running.load(Ordering::SeqCst) {
            return Err("Already running".to_string());
        }

        // What this device was told to do wrong, said once. A run whose
        // device was dropping a tenth of its packets should not have to be
        // guessed at from the counters afterwards.
        if self.config.faults.any() {
            eprintln!(
                "{}: injecting faults: {:?}",
                self.config.name, self.config.faults
            );
        }

        self.running.store(true, Ordering::SeqCst);
        let running = self.running.clone();
        let config = self.config.clone();
        let stats = self.stats.clone();

        let handle = thread::spawn(move || {
            let standing = config.standing.clone();
            let name = config.name.clone();
            let still_running = running.clone();
            run_kind(config, running, stats);
            // A device whose thread ends while it is meant to be running has
            // stopped being simulated, whether or not it said why: the
            // readiness socket says so, and keeps the first reason it was
            // given.
            if still_running.load(Ordering::SeqCst) {
                standing.failed(&format!(
                    "{name}: stopped being simulated; see what tcs-sim said"
                ));
            }
        });

        self.thread_handle = Some(handle);
        Ok(())
    }

    /// Have it send, or be silent: its panel's button. Its simulation is there
    /// either way. For a part the vehicle drives -- a heater -- the button
    /// is its power instead: disabled, it stays off whatever it is sent, and
    /// enabled, it takes the latest it was sent at once. See
    /// [`crate::node::physical::Power`].
    ///
    /// # Arguments
    ///
    /// * `sending` - Whether it is to send, or for a driven part be enabled.
    pub fn send(&self, sending: bool) {
        self.config.sending.store(sending, Ordering::SeqCst);
        if let Some(attachment) = &self.config.attachment {
            attachment.enable(sending);
        }
    }

    /// Says what a part the vehicle drives is doing, in words for its
    /// panel: see [`crate::node::physical::Attachment::driving_said`].
    ///
    /// # Returns
    ///
    /// What it is doing, or empty for a device that drives nothing.
    pub fn driving_said(&self) -> String {
        self.config
            .attachment
            .as_ref()
            .map(crate::node::physical::Attachment::driving_said)
            .unwrap_or_default()
    }

    /// What this device is to the physical model's world, if it is joined
    /// to it: what its panel reads its packets by.
    ///
    /// # Returns
    ///
    /// The attachment, or `None` for a device that is not joined.
    pub fn attachment(&self) -> Option<&crate::node::physical::Attachment> {
        self.config.attachment.as_ref()
    }

    /// Stops the device's simulation, and waits for its thread to end.
    ///
    /// A packet is counted once the whole of it has been written, which can
    /// be a moment after the other end has read it. Once this returns
    /// everything that was written has been counted, so what is to be held
    /// to [`Self::stats`] asks for them after it.
    pub fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.thread_handle.take() {
            let _ = handle.join();
        }
    }

    /// Check if the device is running
    pub fn _is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// This device's name, as the tcspecial configuration file gives it.
    #[cfg(test)]
    pub fn name(&self) -> &str {
        &self.config.name
    }

    /// Copies out the current statistics.
    ///
    /// # Returns
    ///
    /// The counts and the last packet each way, as they are now.
    ///
    /// # Panics
    ///
    /// If the device's thread panicked holding the statistics.
    pub fn stats(&self) -> DeviceStats {
        let guard = self.stats.lock().unwrap();
        DeviceStats {
            packets_sent: guard.packets_sent,
            packets_recv: guard.packets_recv,
            bytes_sent: guard.bytes_sent,
            bytes_recv: guard.bytes_recv,
            last_sent: guard.last_sent,
            last_recv: guard.last_recv,
            #[cfg(test)]
            moved: guard.moved.clone(),
        }
    }
}

/// What the device's thread does, done by hand, for the screenshots the
/// manual shows (see `crate::shots`): the same packet made the same way, with
/// the endpoint it would have gone over left out.
#[cfg(test)]
impl SimulatedDevice {
    /// Takes one turn of a device that sends on its own, as its thread
    /// does once a packet interval: a packet made, faults and all, if one
    /// is due, and counted as gone.
    ///
    /// # Arguments
    ///
    /// * `at`  - When the turn is taken, which the panel shows as the time
    ///           the packet went, so that a picture says the same time
    ///           whenever it is made.
    /// * `rng` - Where the random faults come from.
    pub fn take_a_turn(&self, at: tcsprotocol::Timestamp, rng: &mut impl Rng) {
        let pacing = Pacing::read(&self.config);
        if !pacing.a_packet_is_due(self.config.triggered, 0) {
            return;
        }
        let mut guard = self.stats.lock().unwrap();
        let sent = guard.packets_sent;
        if let Produce::Send(packet) =
            a_packet(&self.config, &pacing, sent, rng)
        {
            guard.bytes_sent += packet.len() as u64;
            guard.a_packet_has_gone(&packet);
            guard.last_sent.time = Some(at);
        }
    }

    /// Takes what the vehicle drove a part's lines to, as a heater's thread
    /// does when its datagram arrives: the part it is joined to in the world
    /// is driven by it.
    ///
    /// # Arguments
    ///
    /// * `lines` - What the lines were driven to, as the one number they
    ///             are: 1 for a heater's on and 0 for its off.
    pub fn take_a_drive(&self, lines: u64) {
        crate::node::physical::driven(
            &self.config.attachment,
            &self.config.name,
            &lines.to_be_bytes(),
        );
    }
}

/// The longest a test waits for what ought to happen: reached only where it
/// is not going to.
#[cfg(test)]
pub(crate) const MOST: Duration = Duration::from_secs(10);

/// What the tests of the kinds of device wait on, so that none of them
/// sleeps and looks again: the device says that it is there, and that it has
/// counted a packet.
#[cfg(test)]
impl SimulatedDevice {
    /// Starts the device, and waits until its simulation has been made: its
    /// path is there to be opened, its socket bound.
    ///
    /// # Panics
    ///
    /// If it could not be started or made, saying why.
    pub fn start_and_wait(&mut self) {
        self.start().expect("the device starts");
        if let Err(why) = self.config.standing.wait(MOST) {
            panic!("{} was not simulated: {why}", self.config.name);
        }
    }

    /// Waits until what the device has counted is as asked, or a time is up.
    ///
    /// # Arguments
    ///
    /// * `most`     - The longest to wait: [`MOST`] for what ought to
    ///                happen, and less for what ought not to.
    /// * `happened` - Whether the counts are as asked.
    ///
    /// # Returns
    ///
    /// Whether they came to be.
    pub fn within(
        &self,
        most: Duration,
        happened: impl Fn(&DeviceStats) -> bool,
    ) -> bool {
        let guard = self.stats.lock().unwrap();
        let moved = guard.moved.clone();
        let (_guard, waited) = moved
            .wait_timeout_while(guard, most, |stats| !happened(stats))
            .unwrap();
        !waited.timed_out()
    }
}

/// Waits until there is something to read, or a time is up.
///
/// # Arguments
///
/// * `from` - What is to be read: a socket, or the handler's end of a pty.
/// * `most` - The longest to wait: [`MOST`] for what ought to come, and less
///            for what ought not to.
///
/// # Returns
///
/// Whether there is.
///
/// # Panics
///
/// If it cannot be waited on.
#[cfg(test)]
pub(crate) fn arrives_within(
    from: &impl tcsos::wait::Waitable,
    most: Duration,
) -> bool {
    use tcsos::wait::{wait, Ready, Watch};

    let mut set = [Watch::new(from.source(), Ready::READ)];
    wait(&mut set, Some(most)).expect("it can be waited on");
    set[0].got.read
}

impl Drop for SimulatedDevice {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Makes a path a link to another, refusing to displace anything else.
///
/// A link the simulator itself left behind -- from a run that was killed
/// rather than stopped -- is replaced, since it points at a pty that no longer
/// exists. Anything else at that path is somebody else's: a real port, a file,
/// a directory. The refusal says which, because "permission denied" on
/// `/dev/ttyS0` and "there is a real device there" call for different answers.
///
/// # Arguments
///
/// * `path`     - The configured path a handler opens.
/// * `leads_to` - What it is to lead to, such as a pty's slave.
///
/// # Returns
///
/// Nothing, once the link is made.
///
/// # Errors
///
/// A message if a character device or anything but a link is at `path`,
/// if an old link cannot be removed, or if the link cannot be made.
#[cfg(target_os = "linux")]
pub(crate) fn make_the_path_lead_to(
    path: &Path,
    leads_to: &str,
) -> Result<(), String> {
    match tcsos::fs::symlink_metadata(path) {
        Ok(found) if found.file_type().is_symlink() => {
            tcsos::fs::remove_file(path).map_err(|e| {
                format!(
                    "{} is a link left by an earlier run and cannot be \
                     replaced: {e}",
                    path.display()
                )
            })?;
        }
        Ok(found)
            if tcsos::fs::kind_of(&found) == tcsos::fs::Kind::CharDevice =>
        {
            return Err(format!(
                "{} is a real serial device, so the simulator will not stand \
                 in for it: point the tcspecial configuration at a path it may \
                 create, such as /tmp/{}",
                path.display(),
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "ttyS0".to_string())
            ))
        }
        Ok(_) => {
            return Err(format!(
                "{} already exists and is not a link the simulator made, so it \
                 is left alone",
                path.display()
            ))
        }
        Err(_) => {}
    }

    symlink(leads_to, path).map_err(|e| {
        format!(
            "{} cannot be made to lead to {leads_to}: {e}",
            path.display()
        )
    })
}

/// How long a wait is taken in one go.
///
/// The waits here are as long as the simulator file says, up to ten seconds,
/// and Stop has to be answered sooner than that: a thread asleep for a packet
/// interval cannot see that it has been told to stop. So every wait is taken
/// in slices and the flag is read between them.
const WAIT_SLICE: Duration = Duration::from_millis(50);

/// Waits, giving up early if the device has been stopped.
///
/// # Arguments
///
/// * `how_long` - How long to wait; taken in slices of `WAIT_SLICE`.
/// * `running`  - The device's flag, read between slices.
///
/// # Returns
///
/// Whether it is still running, so a caller can abandon the rest of what
/// it was doing.
pub(crate) fn wait_while_running(
    how_long: Duration,
    running: &AtomicBool,
) -> bool {
    let until = Instant::now() + how_long;

    loop {
        if !running.load(Ordering::SeqCst) {
            return false;
        }

        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }

        thread::sleep(left.min(WAIT_SLICE));
    }
}

/// Sends one packet, a segment at a time.
///
/// What a simulator file means by a segment: a packet of `packet` bytes
/// reaches the handler in pieces of `segment_size`, `segment_interval` apart,
/// the last piece short where the size does not divide the packet. The pieces
/// are cut from one packet rather than generated one by one, which is the
/// difference between a packet in four pieces and four small packets.
///
/// A segment size of zero, or one no smaller than the packet, sends the
/// packet whole. That is what a file saying nothing about segments asks for,
/// since the size then comes from the packet size itself -- so the behaviour
/// of every file written before this existed is unchanged.
///
/// The wait falls between segments, never before the first or after the last:
/// what follows the last segment is the rest of the packet interval, which
/// the caller waits out.
///
/// # Arguments
///
/// * `packet`           - The whole packet; an empty one sends nothing.
/// * `segment_size`     - The bytes in a segment; zero sends it whole.
/// * `segment_interval` - The wait between segments.
/// * `running`          - The device's flag; cleared, it stops between
///                        segments.
/// * `send`             - Writes one segment, returning the bytes that went.
///
/// # Returns
///
/// The bytes that went and whether the whole packet did -- a packet cut
/// short by a stop or a failed write is not counted as sent, though the
/// bytes that did go are.
pub(crate) fn send_in_segments(
    packet: &[u8],
    segment_size: usize,
    segment_interval: Duration,
    running: &AtomicBool,
    send: &mut impl FnMut(&[u8]) -> std::io::Result<usize>,
) -> (u64, bool) {
    if packet.is_empty() {
        return (0, false);
    }

    let size = if segment_size == 0 {
        packet.len()
    } else {
        segment_size
    };

    let mut sent = 0;
    for (n, segment) in packet.chunks(size).enumerate() {
        if n > 0 && !wait_while_running(segment_interval, running) {
            return (sent, false);
        }

        match send(segment) {
            Ok(went) => sent += went as u64,
            Err(_) => return (sent, false),
        }
    }

    (sent, true)
}

/// What becomes of one packet.
///
/// A device that works always sends. One with faults may send something else,
/// or nothing: dropping a packet and having gone silent are both nothing to
/// the handler, which is the point of them -- a handler cannot tell a device
/// that skipped a packet from one that never had it.
pub(crate) enum Produce {
    /// Send these bytes, which may not be the bytes that were generated.
    Send(Vec<u8>),
    /// Send nothing at all.
    Nothing,
}

/// Makes the packet this pass should send, and does to it whatever the
/// faults ask.
///
/// The order is the order a real fault would happen in. A dropped packet is
/// never generated, there being nothing yet to corrupt. A truncated packet is
/// cut before it is corrupted, so that the corruption lands in what is
/// actually sent rather than in the part that was cut off.
///
/// # Arguments
///
/// * `config` - The device's configuration, which gives its faults and
///              what it is joined to in the world.
/// * `pacing` - What the window has the device's packet size at.
/// * `sent`   - How many packets have gone so far, which the faults that
///              are counted rather than random need: a device that goes
///              quiet after a hundred packets has to know it has sent a
///              hundred.
/// * `rng`    - Where the random bytes and random faults come from.
///
/// # Returns
///
/// The bytes to send, or nothing.
pub(crate) fn a_packet(
    config: &DeviceConfig,
    pacing: &Pacing,
    sent: u64,
    rng: &mut impl Rng,
) -> Produce {
    a_packet_from(config, pacing, sent, rng, |rng, size| {
        (0..size).map(|_| rng.gen()).collect()
    })
}

/// Makes the packet this pass should send from bytes `generate` gives, and
/// does to it whatever the faults ask, as [`a_packet`] does with random
/// bytes.
///
/// `generate` is asked only for a packet that is to go: a dropped packet, or
/// one from a device gone quiet, takes nothing from it.
///
/// # Arguments
///
/// * `config`   - The device's configuration, which gives its faults and
///                what it is joined to in the world.
/// * `pacing`   - What the window has the device's packet size at.
/// * `sent`     - How many packets have gone so far.
/// * `rng`      - Where the random faults come from.
/// * `generate` - Makes a packet's bytes, given `rng` and the packet size.
///
/// # Returns
///
/// The bytes to send, or nothing.
pub(crate) fn a_packet_from<R: Rng>(
    config: &DeviceConfig,
    pacing: &Pacing,
    sent: u64,
    rng: &mut R,
    generate: impl FnOnce(&mut R, usize) -> Vec<u8>,
) -> Produce {
    let faults = &config.faults;

    // A heater sends nothing. What it is for is being driven: the vehicle
    // writes a decision to it and the heater it is joined to is switched, so a
    // packet of its own would be bytes nothing reads. Its packet interval is
    // how often it looks for that decision, which is the one thing its pacing
    // still means.
    if matches!(
        config.attachment,
        Some(crate::node::physical::Attachment::Drives { .. })
    ) {
        return Produce::Nothing;
    }

    // Browned out, or too hot or cold: silent, its link still open, as the
    // part answers nothing. A stream also hangs up: see `hangs_up`.
    if config.depends.as_ref().is_some_and(|d| !d.works(sent)) {
        return Produce::Nothing;
    }
    let sent = counted(config, sent);

    // Gone quiet and still connected: what a wedged instrument looks like
    // from the handler's end, and harder to notice than one that closed.
    if faults.silent_after > 0 && sent >= faults.silent_after {
        return Produce::Nothing;
    }

    if happens(faults.drop_percent, rng) {
        return Produce::Nothing;
    }

    // A sensor joined to the world sends what its terminal is, in the
    // encoding its own conversion reads back: see `crate::node::physical`.
    // Every other device sends bytes from the generator, which is what this
    // simulator did for everything before there was a world to read.
    //
    // The packet size is not consulted. What a reading of this sensor is, is
    // the format's business -- two bytes or three -- and a size that
    // disagreed with it would be a reading the vehicle could not parse. A
    // device configuration whose read_size does not match its conversion's
    // format is a fault in that file, and the vehicle finds it.
    let mut packet: Vec<u8> = match config
        .attachment
        .as_ref()
        .and_then(crate::node::physical::Attachment::reading)
    {
        // Records that are quenched, or none to send: nothing goes.
        Some(reading) if reading.is_empty() => return Produce::Nothing,
        Some(reading) => reading,
        None => generate(rng, pacing.packet_size),
    };

    // A packet of one byte is left alone: there is no length that is both
    // shorter than one and not empty, and an empty packet is the dropping
    // fault rather than this one.
    if packet.len() > 1 && happens(faults.truncate_percent, rng) {
        // Shorter than it was, and never empty. Never its own length either:
        // a packet with every byte still in it was not truncated, so keeping
        // it in range would have a file asking for a tenth of its packets
        // truncated quietly get fewer -- the same reason corrupt() never
        // leaves a byte as it found it.
        let keep = rng.gen_range(1..packet.len());
        packet.truncate(keep);
    }

    if !packet.is_empty() && happens(faults.corrupt_percent, rng) {
        let which = rng.gen_range(0..packet.len());
        packet[which] = corrupt(packet[which], rng);
    }

    // What leaves the sensor is what the thermostats read, faults and all.
    for thermostat in &config.thermostats {
        thermostat.sample(&config.name, &packet);
    }

    Produce::Send(packet)
}

/// One byte, altered.
///
/// Never the byte it was: something is added to it, and never nothing. A
/// corruption that left the value alone would be a fault that did not happen,
/// and a run that was told to corrupt a tenth of its packets would quietly
/// corrupt fewer. Zero is not used as the replacement either -- a zero is a
/// plausible value and would pass for data, where a byte that has changed is
/// wrong in the way a checksum or a sequence number is meant to catch.
fn corrupt(byte: u8, rng: &mut impl Rng) -> u8 {
    byte.wrapping_add(rng.gen_range(1..=255u8))
}

/// Decides whether something that happens `percent` times in a hundred
/// happens now.
///
/// # Arguments
///
/// * `percent` - How often, 0 to 100; 0 is never and 100 always.
/// * `rng`     - Where the chance comes from.
///
/// # Returns
///
/// Whether it happens.
fn happens(percent: u32, rng: &mut impl Rng) -> bool {
    match percent {
        0 => false,
        100 => true,
        percent => rng.gen_range(0..100) < percent,
    }
}

/// Picks how much later than it should this packet is.
///
/// Waited before the packet goes rather than added to the interval, which is
/// what makes it jitter and not a slower rate: the pass still ends when the
/// interval ends, so a device told to send every second still sends every
/// second, with the packet itself a little late inside that. Late and never
/// early, because early would be the simulator sending before the interval
/// its own configuration asked for.
///
/// # Arguments
///
/// * `config` - The device's configuration, whose `jitter` fault is the
///              most a packet may be late.
/// * `rng`    - Where the chance comes from.
///
/// # Returns
///
/// A delay from zero to the jitter, evenly spread; zero if there is none.
pub(crate) fn lateness(config: &DeviceConfig, rng: &mut impl Rng) -> Duration {
    let jitter = config.faults.jitter;
    if jitter.is_zero() {
        return Duration::ZERO;
    }
    Duration::from_micros(rng.gen_range(0..=jitter.as_micros() as u64))
}

/// Whether this request goes unanswered.
///
/// What exercises a handler's own waiting: a trigger sent and nothing returned
/// is the case a response timeout exists for.
pub(crate) fn ignore_this_request(
    config: &DeviceConfig,
    rng: &mut impl Rng,
) -> bool {
    happens(config.faults.ignore_trigger_percent, rng)
}

/// Says how many packets a device has sent since it last started, which
/// its counted faults count: since the run began, or since its power or
/// its temperature last came back.
///
/// # Arguments
///
/// * `config` - The device's configuration.
/// * `sent`   - How many it has sent in all.
///
/// # Returns
///
/// How many since it started.
fn counted(config: &DeviceConfig, sent: u64) -> u64 {
    config.depends.as_ref().map_or(sent, |d| d.counted(sent))
}

/// Says whether a device that depends on the world was off when it last
/// looked.
///
/// # Arguments
///
/// * `config` - The device's configuration.
///
/// # Returns
///
/// True while it is off.
fn is_off(config: &DeviceConfig) -> bool {
    config.depends.as_ref().is_some_and(|d| d.was_off())
}

/// Looks at the world, and says whether a device works now: a stream takes
/// a connection only then, there being no part at its end to answer
/// otherwise. Looked at here and not only as packets are made, since a
/// stream with no connection makes none.
///
/// # Arguments
///
/// * `config` - The device's configuration.
/// * `sent`   - How many packets it has sent in all.
///
/// # Returns
///
/// True for one that works, and for one that depends on nothing.
pub(crate) fn works(config: &DeviceConfig, sent: u64) -> bool {
    config.depends.as_ref().is_none_or(|d| d.works(sent))
}

/// Has a stream that has hung up count its packets afresh, as it does its
/// own.
///
/// # Arguments
///
/// * `config` - The device's configuration.
pub(crate) fn hung_up(config: &DeviceConfig) {
    if let Some(depends) = &config.depends {
        depends.restart();
    }
}

/// Whether the device hangs up now, for the kinds with a link to hang up:
/// told to after so many packets, or off, the part at its end having
/// stopped.
pub(crate) fn hangs_up(config: &DeviceConfig, sent: u64) -> bool {
    let sent = counted(config, sent);
    is_off(config)
        || (config.faults.close_after > 0 && sent >= config.faults.close_after)
}

/// What the sender threads read out of the shared configuration each time
/// round, since the window can change any of it while a device runs.
pub(crate) struct Pacing {
    pub(crate) sending: bool,
    pub(crate) packet_size: usize,
    pub(crate) segment_size: usize,
    pub(crate) packet_interval: Duration,
    pub(crate) segment_interval: Duration,
}

impl Pacing {
    /// Reads the pacing out of the shared configuration as it is now.
    ///
    /// # Arguments
    ///
    /// * `config` - The device's configuration, which the window changes.
    ///
    /// # Returns
    ///
    /// Whether it is sending, its sizes in bytes and its intervals.
    pub(crate) fn read(config: &DeviceConfig) -> Self {
        Self {
            sending: config.sending.load(Ordering::SeqCst),
            packet_size: config.packet_size.load(Ordering::SeqCst) as usize,
            segment_size: config.segment_size.load(Ordering::SeqCst) as usize,
            packet_interval: Duration::from_millis(
                config.packet_interval_ms.load(Ordering::SeqCst) as u64,
            ),
            segment_interval: Duration::from_millis(
                config.segment_interval_ms.load(Ordering::SeqCst) as u64,
            ),
        }
    }

    /// Whether this device produces anything at all. A packet interval of
    /// zero is a device that is connected and silent.
    pub(crate) fn produces(&self) -> bool {
        !self.packet_interval.is_zero()
    }

    /// Whether a packet is due now.
    ///
    /// For a device that sends on its own, every pass of its loop: the
    /// interval is waited out at the end of the pass rather than tested here.
    /// For one that answers requests, exactly when a request has arrived, so
    /// that a trigger is answered once and silence is answered not at all.
    ///
    /// Never for a device whose panel has it silent: its simulation is there,
    /// and nothing goes over it.
    ///
    /// # Arguments
    ///
    /// * `triggered` - Whether the device answers requests rather than
    ///                 sending on its own.
    /// * `asked`     - The bytes of request just read, for one that answers.
    ///
    /// # Returns
    ///
    /// Whether to make and send a packet this pass.
    pub(crate) fn a_packet_is_due(
        &self,
        triggered: bool,
        asked: usize,
    ) -> bool {
        if !self.sending {
            false
        } else if triggered {
            asked > 0
        } else {
            self.produces()
        }
    }
}

/// Waits out what is left of the packet interval after a packet has gone.
///
/// The segments of a packet are sent inside the interval rather than on top
/// of it, so the packet rate is what the file says for as long as the
/// segments fit in it. A segmentation that takes longer than the interval
/// makes packets late instead of overlapping the next one, which is the
/// lesser of two wrong answers: the alternative is a device that quietly
/// sends more than it was asked to.
///
/// # Arguments
///
/// * `pacing`  - The pacing, which gives the packet interval.
/// * `since`   - When this pass began.
/// * `running` - The device's flag; cleared, the wait ends early.
pub(crate) fn wait_out_packet(
    pacing: &Pacing,
    since: Instant,
    running: &AtomicBool,
) {
    let left = pacing
        .packet_interval
        .saturating_sub(since.elapsed())
        // A device that produces nothing still has to notice Stop, and a
        // loop with no wait in it at all would spin.
        .max(Duration::from_millis(if pacing.produces() {
            0
        } else {
            10
        }));

    wait_while_running(left, running);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcsos::sync::atomic::AtomicU32;

    /// Makes a device with faults, for the tests below. Everything else is
    /// what a device that works has.
    ///
    /// # Arguments
    ///
    /// * `faults` - The faults it is to inject.
    ///
    /// # Returns
    ///
    /// Its configuration: UDP to 127.0.0.1:5000, twelve-byte packets every
    /// 100 ms, sending.
    fn with(faults: Faults) -> DeviceConfig {
        DeviceConfig {
            attachment: None,
            depends: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol: DeviceProtocol::Udp,
            address: "127.0.0.1".to_string(),
            port: 5000,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered: false,
            faults,
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(12)),
            packet_interval_ms: Arc::new(AtomicU32::new(100)),
            segment_interval_ms: Arc::new(AtomicU32::new(100)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
        }
    }

    fn pacing_of(config: &DeviceConfig) -> Pacing {
        Pacing::read(config)
    }

    /// A device with no faults sends every packet, whole, as it always did.
    #[test]
    fn a_device_with_no_faults_sends_every_packet_whole() {
        let config = with(Faults::default());
        let pacing = pacing_of(&config);
        let mut rng = rand::thread_rng();

        for sent in 0..20 {
            match a_packet(&config, &pacing, sent, &mut rng) {
                Produce::Send(packet) => assert_eq!(packet.len(), 12),
                Produce::Nothing => {
                    panic!("a device that works dropped a packet")
                }
            }
        }
    }

    /// The percentages are tested at their ends, where they are certain.
    ///
    /// A tenth of anything cannot be asserted from one run without either a
    /// seed or a tolerance, and both would be testing the distribution rather
    /// than the plumbing. Nought and a hundred say whether the knob is
    /// connected, which is the part that can be got wrong.
    #[test]
    fn every_packet_or_none_of_them_is_what_the_ends_of_a_percentage_mean() {
        let mut rng = rand::thread_rng();

        let all_dropped = with(Faults {
            drop_percent: 100,
            ..Faults::default()
        });
        for sent in 0..10 {
            assert!(
                matches!(
                    a_packet(
                        &all_dropped,
                        &pacing_of(&all_dropped),
                        sent,
                        &mut rng
                    ),
                    Produce::Nothing
                ),
                "a device dropping everything sent something"
            );
        }

        let all_truncated = with(Faults {
            truncate_percent: 100,
            ..Faults::default()
        });
        for sent in 0..20 {
            match a_packet(
                &all_truncated,
                &pacing_of(&all_truncated),
                sent,
                &mut rng,
            ) {
                Produce::Send(packet) => {
                    // Shorter than the twelve asked for, and not empty.
                    // Twelve would be a packet that was not truncated, which
                    // is what a file asking for every packet to be truncated
                    // did not ask for; empty would be the dropping fault.
                    assert!(
                        (1..12).contains(&packet.len()),
                        "a truncated packet of twelve bytes came back {} bytes \
                         long",
                        packet.len()
                    );
                }
                Produce::Nothing => panic!("truncating is not dropping"),
            }
        }

        // A packet of one byte is the case truncation cannot serve: there is
        // no length both shorter than one and not empty. It goes whole rather
        // than not at all, because not at all is the other fault.
        all_truncated.packet_size.store(1, Ordering::SeqCst);
        for sent in 0..20 {
            match a_packet(
                &all_truncated,
                &pacing_of(&all_truncated),
                sent,
                &mut rng,
            ) {
                Produce::Send(packet) => assert_eq!(
                    packet.len(),
                    1,
                    "a one-byte packet cannot be shortened and must still be \
                     sent"
                ),
                Produce::Nothing => {
                    panic!("a packet too short to truncate was dropped")
                }
            }
        }

        // Corruption is of a byte within a packet, so what can be required of
        // it from outside is that the packet is still a packet: the fault
        // that can be seen from here is a packet whose length changed, which
        // would be truncation wearing the wrong name.
        let all_corrupted = with(Faults {
            corrupt_percent: 100,
            ..Faults::default()
        });
        for sent in 0..20 {
            match a_packet(
                &all_corrupted,
                &pacing_of(&all_corrupted),
                sent,
                &mut rng,
            ) {
                Produce::Send(packet) => assert_eq!(packet.len(), 12),
                Produce::Nothing => panic!("corrupting is not dropping"),
            }
        }
    }

    /// A corrupted byte is never the byte it was.
    ///
    /// Every value, many times over, because the fault is only a fault if it
    /// changes something: a corruption that left a value alone would be a run
    /// that corrupted fewer packets than it was told to, and nothing would
    /// say so.
    #[test]
    fn a_corrupted_byte_is_never_the_byte_it_was() {
        let mut rng = rand::thread_rng();
        for byte in 0..=255u8 {
            for _ in 0..20 {
                assert_ne!(
                    corrupt(byte, &mut rng),
                    byte,
                    "{byte} came back itself"
                );
            }
        }
    }

    /// A device told to go quiet after so many packets goes quiet, and stays
    /// that way: that is what distinguishes it from one that drops a few.
    #[test]
    fn a_device_that_goes_quiet_stays_quiet() {
        let config = with(Faults {
            silent_after: 3,
            ..Faults::default()
        });
        let pacing = pacing_of(&config);
        let mut rng = rand::thread_rng();

        for sent in 0..3 {
            assert!(
                matches!(
                    a_packet(&config, &pacing, sent, &mut rng),
                    Produce::Send(_)
                ),
                "it went quiet after {sent} packets rather than 3"
            );
        }
        for sent in 3..30 {
            assert!(
                matches!(
                    a_packet(&config, &pacing, sent, &mut rng),
                    Produce::Nothing
                ),
                "it spoke again after going quiet, at {sent}"
            );
        }
    }

    /// Jitter is a wait before a packet goes, bounded by what was asked for,
    /// and never negative: a packet is late or on time, never early.
    #[test]
    fn jitter_is_bounded_and_never_early() {
        let none = with(Faults::default());
        let mut rng = rand::thread_rng();
        assert_eq!(lateness(&none, &mut rng), Duration::ZERO);

        let jittery = with(Faults {
            jitter: Duration::from_millis(20),
            ..Faults::default()
        });
        for _ in 0..200 {
            let late = lateness(&jittery, &mut rng);
            assert!(
                late <= Duration::from_millis(20),
                "{late:?} is later than the 20 ms asked for"
            );
        }
    }

    /// A request is ignored or answered, and at the ends of the percentage it
    /// is certain which.
    #[test]
    fn an_ignored_request_is_one_the_device_does_not_answer() {
        let mut rng = rand::thread_rng();

        let answers = with(Faults::default());
        assert!(!ignore_this_request(&answers, &mut rng));

        let deaf = with(Faults {
            ignore_trigger_percent: 100,
            ..Faults::default()
        });
        for _ in 0..20 {
            assert!(ignore_this_request(&deaf, &mut rng));
        }
    }

    /// Hanging up happens on the packet it was asked for and not before.
    #[test]
    fn a_device_hangs_up_on_the_packet_it_was_told_to() {
        let never = with(Faults::default());
        assert!(!hangs_up(&never, 1000), "a device with no fault hung up");

        let hangs = with(Faults {
            close_after: 5,
            ..Faults::default()
        });
        for sent in 0..5 {
            assert!(!hangs_up(&hangs, sent), "it hung up after {sent}");
        }
        assert!(hangs_up(&hangs, 5));
    }

    /// What a packet is divided into, and what the pieces add up to.
    #[test]
    fn a_packet_is_cut_into_segments_of_the_size_asked_for() {
        let packet: Vec<u8> = (0..12).collect();
        let running = AtomicBool::new(true);

        let mut went: Vec<Vec<u8>> = Vec::new();
        let (bytes, whole) = send_in_segments(
            &packet,
            5,
            Duration::ZERO,
            &running,
            &mut |segment| {
                went.push(segment.to_vec());
                Ok(segment.len())
            },
        );

        assert!(whole, "the whole packet went");
        assert_eq!(bytes, 12);
        assert_eq!(
            went.iter().map(|s| s.len()).collect::<Vec<_>>(),
            vec![5, 5, 2],
            "twelve bytes in fives is two whole segments and a short one"
        );
        assert_eq!(
            went.concat(),
            packet,
            "the segments are the one packet, in order, rather than packets of \
             their own"
        );
    }

    /// A size that does not divide the packet sends it whole: zero, which is
    /// what no segment size at all comes to, and any size the packet already
    /// fits in.
    #[test]
    fn a_packet_goes_whole_when_nothing_divides_it() {
        let packet: Vec<u8> = (0..12).collect();
        let running = AtomicBool::new(true);

        for segment_size in [0, 12, 100] {
            let mut went: Vec<Vec<u8>> = Vec::new();
            let (bytes, whole) = send_in_segments(
                &packet,
                segment_size,
                Duration::ZERO,
                &running,
                &mut |segment| {
                    went.push(segment.to_vec());
                    Ok(segment.len())
                },
            );

            assert!(whole);
            assert_eq!(bytes, 12);
            assert_eq!(
                went.len(),
                1,
                "a segment size of {segment_size} divided the packet"
            );
            assert_eq!(went[0], packet);
        }
    }

    /// The wait falls between segments: three of them 40 ms apart take 80 ms,
    /// not 120 -- nothing is waited before the first segment or after the
    /// last, because what follows the last is the rest of the packet
    /// interval.
    #[test]
    fn the_wait_falls_between_segments_and_nowhere_else() {
        let packet = vec![0u8; 3];
        let running = AtomicBool::new(true);

        let started = Instant::now();
        let (_, whole) = send_in_segments(
            &packet,
            1,
            Duration::from_millis(40),
            &running,
            &mut |s| Ok(s.len()),
        );
        let took = started.elapsed();

        assert!(whole);
        assert!(
            took >= Duration::from_millis(80),
            "three segments 40 ms apart took {took:?}, so they were not waited \
             between"
        );
        assert!(
            took < Duration::from_millis(110),
            "three segments 40 ms apart took {took:?}, which is a wait too many"
        );
    }

    /// Stopped part-way through a packet, the rest of it is abandoned: the
    /// bytes that went are counted and the packet is not.
    #[test]
    fn a_stop_abandons_the_rest_of_the_packet() {
        let packet: Vec<u8> = (0..12).collect();
        let running = AtomicBool::new(true);

        let mut segments = 0;
        let (bytes, whole) = send_in_segments(
            &packet,
            4,
            Duration::from_millis(10),
            &running,
            &mut |segment| {
                segments += 1;
                if segments == 2 {
                    running.store(false, Ordering::SeqCst);
                }
                Ok(segment.len())
            },
        );

        assert_eq!(segments, 2, "the third segment was sent after the stop");
        assert_eq!(bytes, 8, "the bytes that went are counted");
        assert!(!whole, "a packet cut short is not a packet sent");
    }

    /// The segments are sent inside the packet interval rather than on top of
    /// it: what is waited afterwards is the rest of the interval, and nothing
    /// at all where the segments took longer than the whole of it.
    #[test]
    fn the_segments_are_sent_inside_the_packet_interval() {
        let running = AtomicBool::new(true);
        let pacing = Pacing {
            sending: true,
            packet_size: 3,
            segment_size: 1,
            packet_interval: Duration::from_millis(100),
            segment_interval: Duration::from_millis(40),
        };

        // 80 ms of a 100 ms interval already spent on segments.
        let at = Instant::now();
        wait_out_packet(
            &pacing,
            Instant::now() - Duration::from_millis(80),
            &running,
        );
        let waited = at.elapsed();
        assert!(
            waited >= Duration::from_millis(20)
                && waited < Duration::from_millis(60),
            "waited {waited:?} of the 20 ms left of the interval"
        );

        // More spent than the interval allows: the packet is late, and no
        // more waiting is added to it.
        let at = Instant::now();
        wait_out_packet(
            &pacing,
            Instant::now() - Duration::from_millis(200),
            &running,
        );
        let waited = at.elapsed();
        assert!(
            waited < Duration::from_millis(20),
            "waited {waited:?} after an interval that was already spent"
        );
    }

    #[test]
    fn test_device_config() {
        let config = DeviceConfig {
            attachment: None,
            depends: None,
            chip: None,
            thermostats: Vec::new(),
            name: "DH0".to_string(),
            protocol: DeviceProtocol::Udp,
            address: "127.0.0.1".to_string(),
            port: 5000,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            faults: Default::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(12)),
            segment_size: Arc::new(AtomicU32::new(12)),
            packet_interval_ms: Arc::new(AtomicU32::new(1000)),
            segment_interval_ms: Arc::new(AtomicU32::new(1000)),
            sending: Arc::new(tcsos::sync::atomic::AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            triggered: false,
        };

        assert_eq!(config.address, "127.0.0.1");
        assert_eq!(config.port, 5000);
        assert!(config.protocol == DeviceProtocol::Udp);
        // The shared counters are what the sender threads actually read, so
        // check they survive construction.
        assert_eq!(config.packet_size.load(Ordering::Relaxed), 12);
        assert_eq!(config.segment_size.load(Ordering::Relaxed), 12);
        assert_eq!(config.packet_interval_ms.load(Ordering::Relaxed), 1000);
        assert_eq!(config.segment_interval_ms.load(Ordering::Relaxed), 1000);
    }
}
