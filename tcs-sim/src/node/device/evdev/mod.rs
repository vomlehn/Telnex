//! The simulation of an event device: a hand controller's absolute axes.
//!
//! Where its node gives a `sim_address`, tcspecial reaches it over UDP
//! there, and the simulator is a UDP device at that address, sending each
//! reading as tcspecial reads one from the device itself: four bytes an
//! axis, signed, most significant first, in the order of the node's `axes`
//! -- see [`crate::node::device::network`].
//!
//! Where it gives none, its dummy device is an event device tcs-sim makes
//! through the kernel's `uinput`, which lives while tcs-sim holds it: one
//! for each component of the physical model that devices read, named
//! `tcs-sim` and the component's name, with every axis those devices read,
//! so that two vehicles reading one joystick read one event device; and one
//! of its own, named for it, for a device joined to nothing. Its `path` is
//! made a link to the event device the kernel gave, as a line's is made a
//! link to a pseudo-terminal, and the link is taken away as it stops. Every
//! packet interval it sets its axes: to where the world's terminals say,
//! each scaled from minus one and one to the axis's range, or, joined to
//! nothing, to a random value in each axis's range, as every device joined
//! to nothing sends random bytes. See "Evdev Devices: a Joystick" in
//! `docs/tcs-sim-design.rst`, and [`tcsprotocol::node::device::evdev`],
//! which plans which devices share an event device.

use tcsos::sync::Arc;
#[cfg(target_os = "linux")]
use tcsos::sync::{Mutex, OnceLock};
use tcsprotocol::node::device::evdev::{Axis, Planned};

#[cfg(target_os = "linux")]
use crate::device::{could_not_simulate, DeviceConfig, DeviceStats, Pacing};
#[cfg(target_os = "linux")]
use crate::exchange::Turns;
#[cfg(target_os = "linux")]
use crate::running::Running;

#[cfg(target_os = "linux")]
/// How long udev is given to hand an event device tcs-sim made to the user
/// who runs it, by the rule tcs-helpers' `bin/mkuinput` adds: tcspecial,
/// run by that user, could not open it before then.
const UDEV_PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

/// One event device tcs-sim makes, shared by every device that reads it:
/// made by the first of them to start, and destroyed when the last lets go
/// of it.
#[derive(Debug)]
pub struct EventDevice {
    /// What it is to be: its name, its axes and its devices.
    plan: Planned,
    /// The device, once made, which one thread at a time moves; or why it
    /// could not be. Made once, so that a device that could not be made is
    /// not tried again by each of its devices.
    #[cfg(target_os = "linux")]
    made: OnceLock<Result<Mutex<tcsos::linux::evdev::Uinput>, String>>,
}

impl EventDevice {
    /// An event device to be made as `plan` says, not yet made.
    ///
    /// # Arguments
    ///
    /// * `plan` - What it is to be.
    ///
    /// # Returns
    ///
    /// The event device.
    pub fn new(plan: Planned) -> EventDevice {
        EventDevice {
            plan,
            #[cfg(target_os = "linux")]
            made: OnceLock::new(),
        }
    }

    /// Its name, which begins `tcs-sim`.
    ///
    /// # Returns
    ///
    /// The name.
    pub fn name(&self) -> &str {
        &self.plan.name
    }

    /// The event device, made on the first call, and waited for until
    /// udev has given it to the user who runs tcs-sim.
    ///
    /// # Returns
    ///
    /// The device.
    ///
    /// # Errors
    ///
    /// Why it could not be made, naming what gives the user `/dev/uinput`
    /// where that is the cause; the same message to every caller.
    #[cfg(target_os = "linux")]
    fn made(&self) -> Result<&Mutex<tcsos::linux::evdev::Uinput>, String> {
        use tcsos::linux::evdev::{MadeAxis, Uinput};
        self.made
            .get_or_init(|| {
                let axes: Vec<MadeAxis> = self
                    .plan
                    .axes
                    .iter()
                    .map(|axis| MadeAxis {
                        code: axis.code,
                        minimum: axis.minimum,
                        maximum: axis.maximum,
                    })
                    .collect();
                let uinput =
                    Uinput::create(&self.plan.name, &axes).map_err(|e| {
                        format!(
                            "cannot make the event device {:?} through \
                             /dev/uinput: {e}. Run tcs-helpers' bin/mkuinput \
                             with sudo, which lets you make event devices \
                             until the next boot",
                            self.plan.name
                        )
                    })?;
                uinput.wait_until_readable(UDEV_PATIENCE).map_err(|e| {
                    format!(
                        "made the event device {:?}, at {}, and cannot open \
                         it: {e}. Run tcs-helpers' bin/mkuinput with sudo, \
                         whose rule gives you the event devices tcs-sim \
                         makes",
                        self.plan.name,
                        uinput.path()
                    )
                })?;
                Ok(Mutex::new(uinput))
            })
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// What a simulated event device with no `sim_address` plays: its own axes,
/// and the event device it shares.
#[derive(Debug, Clone)]
pub struct Plays {
    /// Its axes, in the order its node names them.
    pub axes: Vec<Axis>,
    /// The event device its path leads to.
    pub device: Arc<EventDevice>,
}

/// Runs a simulated event device: makes its event device, or finds it
/// made, makes its path lead there, and sets its axes every packet
/// interval until it is stopped, when the link is taken away.
///
/// # Arguments
///
/// * `config`  - The device's configuration, whose `evdev` says what it
///               plays.
/// * `running` - Cleared to stop it; the function returns soon after.
/// * `stats`   - Where each setting of its axes is counted as a packet.
#[cfg(target_os = "linux")]
pub fn run_evdev_node(
    config: DeviceConfig,
    running: Arc<Running>,
    stats: Arc<tcsos::sync::Mutex<DeviceStats>>,
) {
    let Some(plays) = config.evdev.clone() else {
        could_not_simulate(
            &config,
            "it is an event device, and nothing says which event device \
             tcs-sim makes for it"
                .to_string(),
        );
        return;
    };
    let uinput = match plays.device.made() {
        Ok(uinput) => uinput,
        Err(why) => {
            could_not_simulate(&config, why);
            return;
        }
    };
    let made = uinput
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .path()
        .to_string();
    let path = std::path::Path::new(&config.address);
    if let Err(why) = crate::device::make_the_path_lead_to(path, &made) {
        could_not_simulate(&config, why);
        return;
    }
    eprintln!(
        "{}: {} leads to {made}, the event device {:?}",
        config.name,
        config.address,
        plays.device.name()
    );
    config.standing.made();

    // Made here, before the loop, and reused.
    let mut values = vec![0i32; plays.axes.len()];
    let mut set: Vec<(u16, i32)> = Vec::with_capacity(plays.axes.len());
    let mut bytes: Vec<u8> = Vec::with_capacity(plays.axes.len() * 4);
    let mut rng = rand::thread_rng();
    use rand::Rng;
    let mut turns = Turns::default();
    while running.is_on() {
        if turns.take(&Pacing::read(&config)) {
            let joined = config
                .attachment
                .as_ref()
                .is_some_and(|world| world.positions(&mut values));
            if !joined {
                for (value, axis) in values.iter_mut().zip(&plays.axes) {
                    *value = rng.gen_range(axis.minimum..=axis.maximum);
                }
            }
            set.clear();
            bytes.clear();
            for (axis, &value) in plays.axes.iter().zip(&values) {
                set.push((axis.code, value));
                bytes.extend_from_slice(&value.to_be_bytes());
            }
            let moved =
                uinput.lock().unwrap_or_else(|e| e.into_inner()).set(&set);
            match moved {
                Ok(()) => {
                    let mut guard = stats.lock().unwrap();
                    guard.bytes_sent += bytes.len() as u64;
                    guard.a_packet_has_gone(&bytes);
                }
                Err(e) => eprintln!(
                    "{}: cannot set the axes of {made}: {e}",
                    config.name
                ),
            }
        }
        running.wait_on(
            tcsos::wait::Source::NONE,
            turns.next(&Pacing::read(&config)),
        );
    }
    taken_away(path, &made);
}

/// Takes away the link a device's path was made, where it still leads to
/// the event device it was made to: anything else there is not this run's
/// to take.
///
/// # Arguments
///
/// * `path` - The device's path.
/// * `made` - The event device it was made to lead to.
#[cfg(target_os = "linux")]
fn taken_away(path: &std::path::Path, made: &str) {
    let ours = tcsos::fs::read_link(path)
        .is_ok_and(|to| to == std::path::Path::new(made));
    if ours {
        if let Err(e) = tcsos::fs::remove_file(path) {
            eprintln!("cannot take away {}: {e}", path.display());
        }
    }
}

// Everywhere but Linux there is no uinput, and the stand-in says so, as
// every simulation that needs one of Linux's devices does: see
// `super::absent`.
#[cfg(not(target_os = "linux"))]
pub use super::absent::run_node as run_evdev_node;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{DeviceProtocol, SimulatedDevice, MOST};
    use tcsos::sync::atomic::{AtomicBool, AtomicU32};
    use tcsprotocol::node::device::evdev::{
        planned, Played, DUMMY_NAME_PREFIX,
    };
    use tcsprotocol::Faults;

    /// An event device's configuration, with no world: its axes are set to
    /// random values in their ranges, every 20 ms.
    ///
    /// # Arguments
    ///
    /// * `name`  - Its name.
    /// * `path`  - Where the handler opens it.
    /// * `plays` - Its axes and its event device.
    ///
    /// # Returns
    ///
    /// Its configuration.
    fn stick(name: &str, path: &str, plays: Plays) -> DeviceConfig {
        DeviceConfig {
            depends: None,
            attachment: None,
            chip: None,
            thermostats: Vec::new(),
            name: name.to_string(),
            protocol: DeviceProtocol::Evdev,
            address: path.to_string(),
            port: 0,
            bus_address: 0,
            can_id: 0,
            can_fd: false,
            gpio_lines: Vec::new(),
            triggered: false,
            faults: Faults::default(),
            own_address: None,
            own_port: None,
            packet_size: Arc::new(AtomicU32::new(4)),
            segment_size: Arc::new(AtomicU32::new(4)),
            packet_interval_ms: Arc::new(AtomicU32::new(20)),
            segment_interval_ms: Arc::new(AtomicU32::new(0)),
            sending: Arc::new(AtomicBool::new(true)),
            standing: Default::default(),
            driven: false,
            polling_interval: None,
            evdev: Some(plays),
            usb: None,
        }
    }

    /// A ratio is scaled to an axis's range: minus one its least value,
    /// one its greatest, nought the middle, rounded; held within the
    /// range beyond them.
    #[test]
    fn a_ratio_is_scaled_to_the_range() {
        use crate::node::physical::scaled;
        assert_eq!(scaled(-1.0, -100, 100), -100);
        assert_eq!(scaled(1.0, -100, 100), 100);
        assert_eq!(scaled(0.0, -100, 100), 0);
        assert_eq!(scaled(0.0, 0, 100), 50);
        assert_eq!(scaled(0.255, 0, 100), 63);
        assert_eq!(scaled(-3.0, 0, 100), 0);
        assert_eq!(scaled(3.0, 0, 100), 100);
        assert_eq!(scaled(1.0, i32::MIN, i32::MAX), i32::MAX);
        assert_eq!(scaled(-1.0, i32::MIN, i32::MAX), i32::MIN);
    }

    /// Two devices reading one joystick, each its own axis, lead to one
    /// event device tcs-sim makes through uinput, which tcspecial judges a
    /// dummy device, with both axes in their ranges; and their links are
    /// taken away as they stop.
    ///
    /// Needs this user to be given /dev/uinput, which needs root, so a
    /// plain `cargo test` leaves it out and `make kernel-dummies-test` runs
    /// it in a virtual machine.
    #[test]
    #[ignore = "needs the kernel's uinput: make kernel-dummies-test"]
    fn two_devices_on_one_joystick_share_an_event_device() {
        let axis = |code, minimum| Axis {
            code,
            minimum,
            maximum: 100,
        };
        let (x, y) = (axis(0x00, -100), axis(0x01, 0));
        let plans = planned(&[
            Played {
                device: "stick_x",
                component: Some("joystick_3_4"),
                axes: vec![(x, Some("x"))],
            },
            Played {
                device: "stick_y",
                component: Some("joystick_3_4"),
                axes: vec![(y, Some("y"))],
            },
        ])
        .expect("planned");
        let shared = Arc::new(EventDevice::new(plans[0].clone()));
        let dir = tempfile::tempdir().expect("a directory");
        let paths = [dir.path().join("stick_x"), dir.path().join("stick_y")];
        let mut devices = Vec::new();
        for ((name, axis), path) in
            [("stick_x", x), ("stick_y", y)].into_iter().zip(&paths)
        {
            let config = stick(
                name,
                &path.to_string_lossy(),
                Plays {
                    axes: vec![axis],
                    device: shared.clone(),
                },
            );
            let standing = config.standing.clone();
            let mut device = SimulatedDevice::new(config);
            device.start().expect("it starts");
            if let Err(why) = standing.wait(MOST) {
                return tcs_testing::dummy_missing("uinput", &why);
            }
            devices.push(device);
        }

        let led = |path: &std::path::Path| {
            tcsos::fs::read_link(path).expect("a link the simulator made")
        };
        assert_eq!(led(&paths[0]), led(&paths[1]), "one event device");
        let event = led(&paths[0]).to_string_lossy().into_owned();
        assert!(
            tcsprotocol::node::device::evdev::judged(
                &tcsprotocol::simulate::Host::this(),
                &event,
            )
            .is_dummy(),
            "{event} is not judged a dummy device"
        );
        for device in &devices {
            let sent = device.stats().packets_sent;
            assert!(
                device.within(MOST, |stats| stats.packets_sent > sent),
                "an axis was never set"
            );
        }
        let read =
            tcsos::linux::evdev::EventDevice::open(&event).expect("it opens");
        for axis in [x, y] {
            let found = read.axis(axis.code).expect("the axis");
            assert_eq!(
                (found.minimum, found.maximum),
                (axis.minimum, axis.maximum),
                "{}'s range",
                axis.name()
            );
            assert!(
                (axis.minimum..=axis.maximum).contains(&found.value),
                "{} at {}",
                axis.name(),
                found.value
            );
        }
        drop(read);

        for mut device in devices {
            device.stop();
        }
        for path in &paths {
            assert!(
                !tcsos::fs::is_symlink(path),
                "{} was left behind",
                path.display()
            );
        }
    }

    /// tcs-helpers' bin/mkuinput, a shell script and so unable to use the
    /// constant, gives the user the event devices whose names begin as
    /// tcspecial's judgement of a dummy event device says: a device the
    /// script gave away and tcspecial judged a real one, or the other way
    /// round, would be a desk's run that cannot read its stick.
    #[test]
    fn mkuinput_gives_away_the_devices_tcspecial_judges_dummies() {
        let script = tcs_testing::tcs_helpers().join("bin/mkuinput");
        let text = tcsos::fs::read_to_string(&script).unwrap_or_else(|error| {
            panic!(
                "could not read {}: {error}: bring the tcs-helpers checkout \
                 up to date",
                script.display()
            )
        });
        let said = format!("ATTRS{{name}}==\\\"{DUMMY_NAME_PREFIX}*\\\"");
        assert_eq!(
            text.matches(&said).count(),
            1,
            "tcs-helpers' bin/mkuinput should match {said}, as \
             tcsprotocol::node::device::evdev::DUMMY_NAME_PREFIX says"
        );
    }
}
