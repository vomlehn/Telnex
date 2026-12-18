//! The simulation of a usb device: a vendor-specific USB device.
//!
//! Where its node gives a `sim_address`, tcspecial reaches it over UDP
//! there, and the simulator is a UDP device at that address, sending each
//! reading as tcspecial reads one from the device's IN endpoint and taking
//! what tcspecial sends its OUT endpoint -- see
//! [`crate::node::device::network`].
//!
//! Where it gives none, its dummy device is played through the kernel's
//! raw-gadget on dummy_hcd's device controller, so that tcspecial finds it
//! on the bus by its IDs and serial number, as it would the hardware. Its
//! readings go out on its IN endpoint, each a transfer of its own, and what
//! tcspecial writes to its OUT endpoint reaches the world, as over UDP:
//! [`crate::exchange`] does the rest, as for every other kind. dummy_hcd has
//! one device controller, and raw-gadget lets a program play one device on
//! it, which stays plugged in until the program ends: so one in a run, as
//! [`tcsprotocol::node::device::usb::one_played`] holds, and a device that
//! is stopped stays on the bus, sending nothing. See "Usb Devices: a
//! Vendor-Specific Device" in `docs/tcs-sim-design.rst`.

#[cfg(target_os = "linux")]
use tcsos::sync::{Arc, Condvar, Mutex};

#[cfg(target_os = "linux")]
use crate::device::{could_not_simulate, DeviceConfig, DeviceStats};
#[cfg(target_os = "linux")]
use crate::exchange::{exchange, Link};
#[cfg(target_os = "linux")]
use crate::running::Running;

/// How long udev is given to hand the played device's usbfs node to the
/// user who runs tcs-sim, by the rule tcs-helpers' `bin/mkusb` adds.
#[cfg(target_os = "linux")]
const UDEV_PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

/// The most bytes one packet of a played endpoint carries: a high-speed
/// bulk endpoint's.
#[cfg(target_os = "linux")]
const MAX_PACKET: u16 = 512;

/// The most bytes one transfer carries either way: raw-gadget's.
#[cfg(target_os = "linux")]
const MOST_TRANSFER: usize = 4096;

/// The latest reading waiting to go out on the IN endpoint: replaced by
/// the next if the vehicle has not taken it, as a sensor's sample is.
#[cfg(target_os = "linux")]
#[derive(Debug, Default)]
struct Waiting {
    /// Its bytes; empty for none waiting.
    bytes: Vec<u8>,
}

/// A played USB device as a link: what goes out is handed to a thread that
/// waits for the vehicle to take it, and what the vehicle sends is put by
/// another into a socket this can wait on, raw-gadget's calls themselves
/// waiting with nothing to wake them.
#[cfg(target_os = "linux")]
struct Played {
    /// The latest reading, and what tells the IN thread one has come.
    waiting: Arc<(Mutex<Waiting>, Condvar)>,
    /// Whether the device has an IN endpoint to send on.
    sends: bool,
    /// Where the OUT thread puts what the vehicle sent; `None` for a device
    /// with no OUT endpoint.
    taken: Option<std::os::unix::net::UnixDatagram>,
}

#[cfg(target_os = "linux")]
impl Link for Played {
    fn source(&self) -> Option<tcsos::wait::Source> {
        use tcsos::wait::Waitable;
        Some(
            self.taken
                .as_ref()
                .map_or(tcsos::wait::Source::NONE, |taken| taken.source()),
        )
    }

    fn receive(&mut self, into: &mut [u8]) -> usize {
        self.taken
            .as_ref()
            .and_then(|taken| taken.recv(into).ok())
            .unwrap_or(0)
    }

    fn send(&mut self, segment: &[u8]) -> std::io::Result<usize> {
        if !self.sends {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "it has no IN endpoint to send on",
            ));
        }
        if segment.len() > MOST_TRANSFER {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "a reading of {} bytes is more than the {MOST_TRANSFER}                      one transfer carries",
                    segment.len()
                ),
            ));
        }
        let (lock, came) = &*self.waiting;
        let mut waiting = lock.lock().unwrap_or_else(|e| e.into_inner());
        // Reused: it holds at most one transfer, so it stops growing.
        waiting.bytes.clear();
        waiting.bytes.extend_from_slice(segment);
        came.notify_one();
        Ok(segment.len())
    }
}

/// Runs a simulated USB device with no `sim_address`: plays it on
/// dummy_hcd, and exchanges its readings and what the vehicle sends it
/// until it is stopped. The device stays plugged in, sending nothing, until
/// tcs-sim ends.
///
/// # Arguments
///
/// * `config`  - The device's configuration, whose `usb` says what it is.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where it counts what it sends and receives.
#[cfg(target_os = "linux")]
pub fn run_usb_node(
    config: DeviceConfig,
    running: Arc<Running>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let Some(usb) = config.usb.clone() else {
        could_not_simulate(
            &config,
            "it is a USB device, and nothing says what it is to be played as"
                .to_string(),
        );
        return;
    };
    let (gadget, path) = match plugged_in(&config.name, &usb) {
        Ok(played) => played,
        Err(why) => {
            could_not_simulate(&config, why);
            return;
        }
    };
    eprintln!(
        "{}: played on dummy_hcd as {}, at {}",
        config.name,
        tcsprotocol::node::device::usb::named(&usb),
        path.display()
    );
    let gadget = Arc::new(gadget);
    let waiting = Arc::new((Mutex::new(Waiting::default()), Condvar::new()));
    if let Some(address) = usb.in_endpoint {
        let (gadget, waiting) = (gadget.clone(), waiting.clone());
        let name = config.name.clone();
        // Lives as long as the device is played, which is until tcs-sim
        // ends: raw-gadget's send waits for the vehicle with nothing to
        // wake it.
        let spawned = std::thread::Builder::new()
            .name(format!("{name} IN"))
            .spawn(move || sends(&name, &gadget, address, &waiting));
        if let Err(e) = spawned {
            could_not_simulate(&config, format!("no thread for its IN: {e}"));
            return;
        }
    }
    let taken = match usb.out_endpoint {
        None => None,
        Some(address) => {
            let (ours, theirs) = match std::os::unix::net::UnixDatagram::pair()
            {
                Ok(pair) => pair,
                Err(e) => {
                    could_not_simulate(&config, format!("no socket pair: {e}"));
                    return;
                }
            };
            if let Err(e) = ours.set_nonblocking(true) {
                could_not_simulate(
                    &config,
                    format!("a socket that waits: {e}"),
                );
                return;
            }
            let (gadget, name) = (gadget.clone(), config.name.clone());
            // Lives as long as the device is played, as the IN thread does.
            let spawned = std::thread::Builder::new()
                .name(format!("{name} OUT"))
                .spawn(move || takes(&name, &gadget, address, &theirs));
            if let Err(e) = spawned {
                could_not_simulate(
                    &config,
                    format!("no thread for its OUT: {e}"),
                );
                return;
            }
            Some(ours)
        }
    };
    config.standing.made();
    let mut link = Played {
        waiting,
        sends: usb.in_endpoint.is_some(),
        taken,
    };
    exchange(&config, &running, &stats, &mut link);
}

/// Plays the device on dummy_hcd, with its IDs, its serial number and its
/// endpoints, and waits until tcspecial can open it.
///
/// # Arguments
///
/// * `name` - The device's name, its product string.
/// * `usb`  - What it is.
///
/// # Returns
///
/// The device and its usbfs node.
///
/// # Errors
///
/// Why it could not be played, with what lets the user play one.
#[cfg(target_os = "linux")]
fn plugged_in(
    name: &str,
    usb: &tcsprotocol::UsbConfig,
) -> Result<(tcsos::linux::raw_gadget::Gadget, std::path::PathBuf), String> {
    use tcsos::linux::raw_gadget::{played, MadeDevice, MadeEndpoint};
    let hint = "Run tcs-helpers' bin/mkusb with sudo, which loads dummy_hcd \
                and raw_gadget and gives you /dev/raw-gadget and the devices \
                played on it, until the next boot";
    let host = tcsprotocol::simulate::Host::this();
    let buses = tcsprotocol::node::device::usb::dummy_buses(&host)
        .map_err(|e| format!("{e}. {hint}"))?;
    let dirs: Vec<&std::path::Path> =
        buses.iter().map(std::path::PathBuf::as_path).collect();
    let endpoint = |address| MadeEndpoint {
        address,
        interrupt: false,
        max_packet: MAX_PACKET,
    };
    let device = MadeDevice {
        vendor: usb.vendor,
        product: usb.product,
        name: name.to_string(),
        // tcspecial finds it by its serial number where it gives one; one
        // that gives none finds it by its IDs, and this one tells it apart
        // from any other.
        serial: usb.serial.clone().unwrap_or_else(|| "tcs-sim".to_string()),
        endpoints: usb
            .in_endpoint
            .into_iter()
            .chain(usb.out_endpoint)
            .map(endpoint)
            .collect(),
    };
    played(device, &dirs, UDEV_PATIENCE).map_err(|e| format!("{e}. {hint}"))
}

/// Sends each reading that comes on the IN endpoint, waiting for the
/// vehicle to take it: for as long as the device is played.
///
/// # Arguments
///
/// * `name`    - The device's name, for a message.
/// * `gadget`  - The device.
/// * `address` - Its IN endpoint.
/// * `waiting` - Where readings come, the latest replacing the one before.
#[cfg(target_os = "linux")]
fn sends(
    name: &str,
    gadget: &tcsos::linux::raw_gadget::Gadget,
    address: u8,
    waiting: &(Mutex<Waiting>, Condvar),
) {
    let (lock, came) = waiting;
    // Made here and reused: a reading is copied out, so that the next can
    // come while this one waits for the vehicle.
    let mut out: Vec<u8> = Vec::with_capacity(MOST_TRANSFER);
    loop {
        {
            let mut held = lock.lock().unwrap_or_else(|e| e.into_inner());
            while held.bytes.is_empty() {
                held = came.wait(held).unwrap_or_else(|e| e.into_inner());
            }
            out.clear();
            out.extend_from_slice(&held.bytes);
            held.bytes.clear();
        }
        if let Err(e) = gadget.send(address, &out) {
            eprintln!("{name}: its IN endpoint failed: {e}");
            return;
        }
    }
}

/// Takes what the vehicle sends the OUT endpoint and passes it on, a
/// datagram for each transfer: for as long as the device is played.
///
/// # Arguments
///
/// * `name`    - The device's name, for a message.
/// * `gadget`  - The device.
/// * `address` - Its OUT endpoint.
/// * `to`      - Where each transfer goes, for the device's link to read.
#[cfg(target_os = "linux")]
fn takes(
    name: &str,
    gadget: &tcsos::linux::raw_gadget::Gadget,
    address: u8,
    to: &std::os::unix::net::UnixDatagram,
) {
    let mut into = [0u8; MOST_TRANSFER];
    loop {
        match gadget.take(address, &mut into) {
            Ok(got) => {
                if let Err(e) = to.send(&into[..got]) {
                    eprintln!(
                        "{name}: what its OUT endpoint took is lost: {e}"
                    );
                    return;
                }
            }
            Err(e) => {
                eprintln!("{name}: its OUT endpoint failed: {e}");
                return;
            }
        }
    }
}

// Everywhere but Linux there is no raw-gadget, and the stand-in says so,
// as every simulation that needs one of Linux's devices does: see
// `super::absent`.
#[cfg(not(target_os = "linux"))]
pub use super::absent::run_node as run_usb_node;

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::device::{DeviceProtocol, SimulatedDevice, MOST};
    use tcsos::sync::atomic::{AtomicBool, AtomicU32};
    use tcsprotocol::Faults;

    /// pid.codes' test vendor and product, which no real device answers to;
    /// another serial number than tcspecial's own dummy-device test plays.
    const VENDOR: u16 = 0x1209;
    const PRODUCT: u16 = 0x0001;
    const SERIAL: &str = "tcs-sim-test";

    /// A USB device tcs-sim plays on dummy_hcd is read and written as the
    /// hardware is: its readings, random with no world, come in on its IN
    /// endpoint each a transfer of the packet's size, and what is written
    /// to its OUT endpoint is counted as a packet that came.
    ///
    /// One test, because dummy_hcd has one device controller, which one
    /// process plays one device on until it ends. Needs this user to be
    /// given /dev/raw-gadget, which needs root, so a plain `cargo test`
    /// leaves it out and `make kernel-dummies-test` runs it in a virtual
    /// machine.
    #[test]
    #[ignore = "needs the kernel's dummy_hcd: make kernel-dummies-test"]
    fn a_usb_device_is_played_on_dummy_hcd() {
        use tcsos::linux::usbfs::{find, Taken, Usb, Wanted};
        use tcsos::wait::{wait, Ready, Watch};

        let usb = tcsprotocol::UsbConfig {
            vendor: VENDOR,
            product: PRODUCT,
            serial: Some(SERIAL.to_string()),
            in_endpoint: Some(0x81),
            out_endpoint: Some(0x02),
            in_transfer: 8,
        };
        let config = DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: "spectrometer".to_string(),
            protocol: DeviceProtocol::Usb,
            address: tcsprotocol::node::device::usb::named(&usb),
            port: 0,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered: false,
            faults: Faults::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(8)),
            segment_size: Arc::new(AtomicU32::new(8)),
            packet_interval_ms: Arc::new(AtomicU32::new(20)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            polling_interval: None,
            evdev: None,
            usb: Some(usb),
        };
        let standing = config.standing.clone();
        let mut device = SimulatedDevice::new(config);
        device.start().expect("it starts");
        if let Err(why) = standing.wait(MOST) {
            return tcs_testing::dummy_missing("usb", &why);
        }
        assert!(
            tcsprotocol::node::device::usb::judged(
                &tcsprotocol::simulate::Host::this(),
                &tcsprotocol::UsbConfig {
                    vendor: VENDOR,
                    product: PRODUCT,
                    serial: Some(SERIAL.to_string()),
                    in_endpoint: None,
                    out_endpoint: None,
                    in_transfer: 0,
                },
            )
            .is_dummy(),
            "the device played is not judged a dummy device"
        );

        let found = find(
            std::path::Path::new("/sys"),
            &Wanted {
                vendor: VENDOR,
                product: PRODUCT,
                serial: Some(SERIAL.to_string()),
            },
        )
        .expect("the device is on the bus");
        let opened = Usb::open(&found, Some(0x81), Some(0x02), 8, 64)
            .unwrap_or_else(|e| panic!("it opens: {e}"));
        let mut set = [Watch::new(
            tcsos::wait::Source::from_raw_fd(opened.source()),
            Ready::READ,
        )];
        wait(&mut set, Some(MOST)).expect("it can be waited on");
        let mut into = [0u8; 8];
        match opened.take(&mut into).expect("a transfer") {
            Taken::Bytes(got) => assert_eq!(got, 8, "a packet's bytes"),
            other => panic!("nothing came on its IN endpoint: {other:?}"),
        }

        let came = device.stats().packets_recv;
        opened.send(b"on").expect("written");
        assert!(
            device.within(MOST, |stats| stats.packets_recv > came),
            "what was written to its OUT endpoint was not counted"
        );
        device.stop();
    }
}
