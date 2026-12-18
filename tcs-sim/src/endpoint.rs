//! What a data handler's endpoint means to the device at its far end.
//!
//! The tcspecial configuration describes the handler's side of the link: what
//! kind of endpoint it is and where. The simulator takes the other end of that,
//! so this is where an endpoint is read -- turned into the configuration a
//! simulated device runs on, and into the line a panel shows for it.
//!
//! The kinds of device tcs-sim cannot simulate are refused by
//! `tcsprotocol::simulable`, which this asks first: the rule is there so
//! that `tcs-verify` asks it of the same files, and saying so is better than
//! simulating something else at that address.
//!
//! What a device then does with the endpoint is in the file for its kind:
//! [`crate::node::device::network::tcp`],
//! [`crate::node::device::network::udp`],
//! [`crate::node::device::device_file`].

use tcsos::sync::atomic::AtomicU32;
use tcsos::sync::Arc;

use tcsprotocol::{DHConfig, EndpointConfig, NetworkProtocol};

use crate::device::{DeviceConfig, DeviceProtocol};
use tcsprotocol::ResolvedSim;

/// Turn a data handler and its simulator settings into the simulator's own
/// configuration.
///
/// The tcspecial configuration describes what tcspecial expects to talk to, so
/// the simulator takes the other end of it: the handler's endpoint becomes the
/// address the simulated device uses. Everything about how the device behaves
/// comes from `sim`, which is what the simulator file settled.
///
/// Attached to nothing, which the simulator itself never is any more -- it
/// asks for the attachment because a device may have one -- so this is the
/// form the tests of the pacing, the faults and the addresses use, and saying
/// `None` in each of them would say nothing to them.
#[cfg(test)]
pub fn device_config_from(
    dh: &DHConfig,
    sim: &ResolvedSim,
) -> Result<DeviceConfig, String> {
    device_config_attached(dh, sim, None)
}

/// And the same, with what this device is joined to in the world.
///
/// `attachment` is what `main` made of the `connects` the simulator file
/// states: `None` for a device joined to nothing, which is every device of
/// a file that has no physical model.
///
/// Apart from the function above so that every test of the pacing, the
/// faults and the addresses goes on saying nothing about the world: what
/// they are about has not changed.
///
/// # Arguments
///
/// * `dh`         - The data handler, from the tcspecial configuration.
/// * `sim`        - Its settings as the simulator file settled them.
/// * `attachment` - What it is joined to in the world, if anything.
///
/// # Returns
///
/// The configuration the simulated device runs on.
///
/// # Errors
///
/// A message naming the handler if it is of a kind the simulator cannot
/// simulate (see `tcsprotocol::simulable`), or its packet size does not
/// fit in 32 bits.
pub fn device_config_attached(
    dh: &DHConfig,
    sim: &ResolvedSim,
    attachment: Option<crate::node::physical::Attachment>,
) -> Result<DeviceConfig, String> {
    // What the simulator cannot be, which is tcsprotocol's rule so that
    // tcs-verify asks it too: see `tcsprotocol::simulable`.
    tcsprotocol::simulable(dh)?;

    let (protocol, address, port, bus_address) =
        match (&dh.endpoint, dh.sim_address) {
            // A device of a type the operating system has no dummy device
            // for, whose node gives a sim_address: tcspecial reaches it over
            // UDP there when the run simulates, which is the only kind of run
            // tcs-sim takes part in, so the simulator is a UDP device there,
            // by the same rule of which end speaks first. See
            // `tcsprotocol::graph::reach::Reach::opened`.
            // Discrete lines whose node gives a sim_address: tcs-sim answers
            // for them there, in the lines' own datagrams rather than as a
            // stream of bytes. See device_gpio.
            (EndpointConfig::Gpio(_), Some(at)) => {
                (DeviceProtocol::GpioUdp, at.ip().to_string(), at.port(), 0)
            }
            (_, Some(at)) => {
                (DeviceProtocol::Udp, at.ip().to_string(), at.port(), 0)
            }
            (EndpointConfig::Network(net), None) => {
                // A Unix socket divides as TCP and UDP divide, and which end
                // binds its path divides with it: the simulator listens at the
                // configured path for a stream, and sends to it from a path of
                // its own for a datagram. See device_unix.
                let protocol = match net.protocol {
                    NetworkProtocol::Tcp => DeviceProtocol::Tcp,
                    NetworkProtocol::Udp => DeviceProtocol::Udp,
                    NetworkProtocol::UnixStream => DeviceProtocol::UnixStream,
                    NetworkProtocol::UnixDgram => DeviceProtocol::UnixDgram,
                    // Refused by `simulable` above, which says why; here only
                    // so that a raw device reaching this is refused and not
                    // run.
                    NetworkProtocol::Raw(_) => {
                        return Err(format!(
                            "{} is reached on a raw socket, which the \
                             simulator does not simulate",
                            dh.name.0
                        ))
                    }
                };
                (protocol, net.address.clone(), net.port, 0)
            }
            (EndpointConfig::DeviceFile(dev), None) => {
                (DeviceProtocol::DeviceFile, dev.path.clone(), 0, 0)
            }
            // A bus the simulator can simply be on: a CAN controller carries
            // every member's frames to every other, so the simulator opens a
            // socket on the same interface and sends the device's frames with
            // the device's identifier. Nothing has to be simulated but the
            // device -- which makes this, on a vcan dummy device, the one kind
            // whose simulation is as faithful as a socket.
            (EndpointConfig::Can(can), None) => {
                (DeviceProtocol::Can, can.interface.clone(), 0, 0)
            }
            // A sensor's buffer the simulator can be: a pty's slave is a
            // character device a handler reads the same way, so the path the
            // handler was told to open is made to lead there. What it does not
            // simulate is the sysfs around it -- the channels and the
            // buffer -- which a handler does not touch either; see device_iio.
            (EndpointConfig::Iio(iio), None) => {
                (DeviceProtocol::Iio, iio.path.clone(), 0, 0)
            }
            // A channel to another core, which a pty simulates both ways: a
            // handler writes a message and reads an answer, and that is what a
            // pty carries. What it does not reproduce is the channel's identity
            // -- there is no sysfs entry saying which service it is -- which
            // the handler's own check allows for; see device_rpmsg.
            (EndpointConfig::Rpmsg(rpmsg), None) => {
                (DeviceProtocol::Rpmsg, rpmsg.path.clone(), 0, 0)
            }
            // Discrete lines, which nothing in user space can drive: the
            // dummy device is the kernel's gpio-sim, whose lines the simulator
            // pulls one way and the other. Found rather than made, as the I2C
            // stub is; see device_gpio.
            (EndpointConfig::Gpio(gpio), None) => {
                (DeviceProtocol::Gpio, gpio.path.clone(), 0, 0)
            }
            // A synchronous line, for which the kernel has no dummy device.
            // Refused by `simulable` above, where the reason is written; said
            // again here rather than assumed.
            (EndpointConfig::Hdlc(_), None) => {
                return Err(format!(
                    "simulated device \"{}\" is on a synchronous line, for \
                     which there is no dummy device",
                    dh.name.0
                ))
            }
            // A line the simulator can be: a pty's slave is a device file with
            // a line discipline behind it, so a handler opens it, sets its
            // terms and reads it exactly as it would a port. The path the
            // handler was told to open is made to lead there; see
            // node::device::serial.
            //
            // The line's terms do not come this way. A pty takes a data rate
            // and ignores it, so what the handler sets them to is between the
            // handler and the kernel, and the simulator has only the path to be
            // at.
            (EndpointConfig::Serial(serial), None) => {
                (DeviceProtocol::Serial, serial.path.clone(), 0, 0)
            }
            // A bus the simulator can be on, though not by being a chip: the
            // kernel's i2c-stub is an adapter whose chips are a bank of
            // registers in memory, and every master on that bus reads and
            // writes the same bank. So the bank is the device, and the
            // simulator fills it; see node::device::i2c. The bus the handler
            // was told to open is made to lead to the stub, as a line's path is
            // made to lead to a pty.
            //
            // And a sensor on a thermal mass with no sim_address is simulated
            // as the device on the bus it is: see node::device::i2c_tmass.
            (
                EndpointConfig::I2c(i2c) | EndpointConfig::I2cTmass(i2c),
                None,
            ) => (DeviceProtocol::I2c, i2c.bus.clone(), 0, i2c.address),
            // A peripheral the simulator can carry the bytes of, though not be:
            // nothing emulates one, a peripheral being a thing a controller
            // clocks, so the simulated device is a pty as for a serial line.
            // The bytes and their pacing are real; the clock, the mode and the
            // word are not simulated at all. See device_spi, which says what
            // that does and does not test.
            //
            // Nothing of the terms comes this way, for the same reason a line's
            // do not: what the handler sets is between the handler and the
            // kernel, and a pty has nowhere to put it.
            //
            // And as for a sensor on an I2C bus, so for one on a SPI bus: see
            // node::device::spi_tmass.
            (
                EndpointConfig::Spi(spi) | EndpointConfig::SpiTmass(spi),
                None,
            ) => (DeviceProtocol::Spi, spi.path.clone(), 0, 0),
            // A hand controller the simulator can be, though not with a
            // pty: its dummy device is an event device made through the
            // kernel's uinput, shared by every device reading one stick,
            // and the path the handler was told to open is made to lead
            // there. Which event device is the plan's, made once every
            // device is known: see node::device::evdev.
            (EndpointConfig::Evdev(evdev), None) => {
                (DeviceProtocol::Evdev, evdev.path.clone(), 0, 0)
            }
            // A PTP clock with no sim_address, which tcs-sim cannot make.
            // Refused by `simulable` above, as an event device is. See
            // node::device::phc.
            (EndpointConfig::Phc(phc), None) => {
                return Err(format!(
                    "simulated device \"{}\" is a PTP clock ({}), which \
                     tcs-sim cannot make",
                    dh.name.0, phc.path
                ))
            }
            // A Bluetooth sensor with no sim_address, which has no dummy
            // device. Refused by `simulable` above, as a USB device is. See
            // node::device::bluetooth.
            (EndpointConfig::Bluetooth(bt), None) => {
                return Err(format!(
                    "simulated device \"{}\" is a Bluetooth sensor ({}), \
                     which has no dummy device yet",
                    dh.name.0,
                    tcsprotocol::node::device::bluetooth::named(bt)
                ))
            }
            // A vendor-specific USB device the simulator can play: through
            // the kernel's raw-gadget, on dummy_hcd's device controller, so
            // that tcspecial finds it on the bus by its IDs as it would the
            // hardware. One in a run; see node::device::usb.
            (EndpointConfig::Usb(usb), None) => (
                DeviceProtocol::Usb,
                tcsprotocol::node::device::usb::named(usb),
                0,
                0,
            ),
            // A camera with no sim_address, which tcs-sim cannot make.
            // Refused by `simulable` above, as a PTP clock is. See
            // node::device::v4l2.
            (EndpointConfig::V4l2(v4l2), None) => {
                return Err(format!(
                    "simulated device \"{}\" is a camera ({}), which \
                     tcs-sim cannot make",
                    dh.name.0, v4l2.path
                ))
            }
        };

    let packet_size = u32::try_from(dh.packet_size).map_err(|_| {
        format!("{} has a packet size too large to simulate", dh.name.0)
    })?;

    // What a CAN device is identified by, which no other kind has: taken
    // from the endpoint rather than from `bus_address`, a CAN identifier
    // being twenty-nine bits where an I2C address is ten.
    let (can_id, can_fd) = match &dh.endpoint {
        EndpointConfig::Can(can) => (can.can_id, can.fd),
        _ => (0, false),
    };

    // And which lines a set of discretes moves, which is the one thing a GPIO
    // device produces: not bytes a file sized.
    // Watched lines it moves, and driven lines -- a gpio_out's and a
    // gpio_inout's -- it watches for what the vehicle drives them to: see
    // `driven`.
    let gpio_lines = match &dh.endpoint {
        EndpointConfig::Gpio(gpio) => gpio.lines(),
        _ => Vec::new(),
    };

    let sending = match &attachment {
        Some(crate::node::physical::Attachment::Drives { power, .. }) => {
            power.enabled_flag()
        }
        _ => Arc::new(tcsos::sync::atomic::AtomicBool::new(false)),
    };

    Ok(DeviceConfig {
        attachment,
        // Set where the world is made: see `joined_to_the_world`.
        depends: None,
        chip: sim.chip.clone(),
        thermostats: Vec::new(),
        bus_address,
        can_id,
        can_fd,
        gpio_lines,
        triggered: dh.mode.polling().is_some(),
        faults: sim.faults,
        // The socket this device answers from, where the simulator file
        // states one. Refused there for the kinds that have none to bind, so
        // what arrives here is for a kind that has.
        own_address: sim.own_address.clone(),
        own_port: sim.own_port,
        name: dh.name.0.clone(),
        protocol,
        address,
        port,
        packet_size: Arc::new(AtomicU32::new(packet_size)),
        segment_size: Arc::new(AtomicU32::new(sim.segment_size)),
        packet_interval_ms: Arc::new(AtomicU32::new(
            sim.packet_interval.as_millis() as u32,
        )),
        segment_interval_ms: Arc::new(AtomicU32::new(
            sim.segment_interval.as_millis() as u32,
        )),
        // A driven part's panel button is its power, so the two are one
        // flag: see `crate::node::physical::Power`.
        sending,
        standing: Default::default(),
        driven: dh.driven,
        polling_interval: sim.polling_interval,
        evdev: None,
        usb: match (&dh.endpoint, dh.sim_address) {
            (EndpointConfig::Usb(usb), None) => Some(usb.clone()),
            _ => None,
        },
    })
}

/// Describes a data handler's endpoint as it reads in its panel.
///
/// # Arguments
///
/// * `endpoint` - The handler's endpoint.
///
/// # Returns
///
/// One line: the kind of endpoint and where it is.
pub fn endpoint_description(endpoint: &EndpointConfig) -> String {
    match endpoint {
        EndpointConfig::Network(net) => {
            let protocol = match net.protocol {
                NetworkProtocol::Tcp => "TCP",
                NetworkProtocol::Udp => "UDP",
                NetworkProtocol::UnixStream => "Unix stream",
                NetworkProtocol::UnixDgram => "Unix datagram",
                NetworkProtocol::Raw(_) => "Raw IP",
            };

            match net.protocol {
                // A Unix socket is named by a path; its port means nothing.
                NetworkProtocol::UnixStream | NetworkProtocol::UnixDgram => {
                    format!("{} {}", protocol, net.address)
                }
                // Nor has an IP datagram a port: its protocol number says
                // which are the device's.
                NetworkProtocol::Raw(number) => {
                    format!("{} {} protocol {}", protocol, net.address, number)
                }
                _ => format!("{} {}:{}", protocol, net.address, net.port),
            }
        }
        EndpointConfig::DeviceFile(dev) => format!("Device {}", dev.path),
        EndpointConfig::Serial(serial) => {
            format!("Serial {} at {}", serial.path, serial.datarate)
        }
        EndpointConfig::I2c(i2c) => {
            format!("I2C {} at {:#04X}", i2c.bus, i2c.address)
        }
        EndpointConfig::Spi(spi) => format!("SPI {} {}", spi.path, spi.mode),
        // The sensors on a thermal mass say what they are, and then where.
        EndpointConfig::I2cTmass(i2c) => format!(
            "I2C temperature sensor {} at {:#04X}",
            i2c.bus, i2c.address
        ),
        EndpointConfig::SpiTmass(spi) => {
            format!("SPI temperature sensor {} {}", spi.path, spi.mode)
        }
        EndpointConfig::Can(can) => {
            format!("CAN {} id {:#x}", can.interface, can.can_id)
        }
        EndpointConfig::Iio(iio) => format!("IIO {}", iio.path),
        EndpointConfig::Evdev(evdev) => format!("evdev {}", evdev.path),
        EndpointConfig::Phc(phc) => format!("PTP clock {}", phc.path),
        EndpointConfig::V4l2(v4l2) => format!("camera {}", v4l2.path),
        EndpointConfig::Usb(usb) => {
            format!("USB {}", tcsprotocol::node::device::usb::named(usb))
        }
        EndpointConfig::Bluetooth(bt) => format!(
            "Bluetooth {}",
            tcsprotocol::node::device::bluetooth::named(bt)
        ),
        EndpointConfig::Rpmsg(rpmsg) => {
            format!("rpmsg {} ({})", rpmsg.path, rpmsg.service)
        }
        EndpointConfig::Gpio(gpio) => {
            let offsets: Vec<String> =
                gpio.lines().iter().map(|n| n.to_string()).collect();
            format!("GPIO {} lines {}", gpio.path, offsets.join(","))
        }
        // A synchronous line: the interface, and whose clock it is on, which
        // is the fact an operator compares against the equipment.
        EndpointConfig::Hdlc(hdlc) => format!(
            "HDLC {} as {}, clock {}",
            hdlc.interface, hdlc.standard, hdlc.clock_type
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcsos::sync::atomic::Ordering;
    use tcsos::time::Duration;
    use tcsprotocol::ResolvedSim;
    use tcsprotocol::{
        BitOrder, CsActive, DHMode, DHName, DeviceFileConfig, I2cConfig,
        NetworkConfig, NetworkProtocol, SerialConfig, SpiConfig, SpiMode,
        StopBits,
    };

    /// Makes simulator settings attached to nothing, with no faults.
    ///
    /// # Arguments
    ///
    /// * `packet_interval_ms`  - The time between packets, in ms.
    /// * `segment_interval_ms` - The time between segments, in ms.
    /// * `segment_size`        - The bytes in a segment.
    ///
    /// # Returns
    ///
    /// The settings.
    fn sim(
        packet_interval_ms: u32,
        segment_interval_ms: u32,
        segment_size: u32,
    ) -> ResolvedSim {
        ResolvedSim {
            depends: Default::default(),
            attached: None,
            chip: None,
            packet_interval: Duration::from_millis(u64::from(
                packet_interval_ms,
            )),
            segment_interval: Duration::from_millis(u64::from(
                segment_interval_ms,
            )),
            polling_interval: None,
            segment_size,
            triggered: false,
            faults: Default::default(),
            own_address: None,
            own_port: None,
            enabled: false,
        }
    }

    #[test]
    fn a_device_handler_simulates_against_its_path() {
        let dh = DHConfig {
            role: None,
            part: None,
            name: DHName::new("DH7"),
            endpoint: EndpointConfig::DeviceFile(DeviceFileConfig {
                path: "/dev/urandom".to_string(),
            }),
            packet_size: 4,
            oc: None,
            ground: None,
            mode: Default::default(),
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };

        let config = device_config_from(&dh, &sim(250, 100, 2)).unwrap();
        assert_eq!(config.address, "/dev/urandom");
        assert!(config.protocol == DeviceProtocol::DeviceFile);
        // The packet size is the tcspecial configuration's; everything else is
        // the simulator file's.
        assert_eq!(config.packet_size.load(Ordering::SeqCst), 4);
        assert_eq!(config.segment_size.load(Ordering::SeqCst), 2);
        assert_eq!(config.packet_interval_ms.load(Ordering::SeqCst), 250);
        assert_eq!(config.segment_interval_ms.load(Ordering::SeqCst), 100);
    }

    /// A device of a type the operating system has no dummy device for,
    /// whose node gives a sim_address, is a UDP device there -- a synchronous
    /// line, which is otherwise refused, included.
    #[test]
    fn a_sim_address_is_simulated_over_udp_where_the_node_says() {
        let on = |endpoint: EndpointConfig| DHConfig {
            role: None,
            part: None,
            name: DHName::new("DH7"),
            endpoint,
            packet_size: 4,
            oc: None,
            ground: None,
            mode: Default::default(),
            stale_interval: None,
            sends_from: None,
            sim_address: Some("127.0.0.1:7950".parse().unwrap()),
            driven: false,
        };
        let rpmsg = on(EndpointConfig::Rpmsg(tcsprotocol::RpmsgConfig {
            path: "/dev/rpmsg0".to_string(),
            service: "device-telemetry".to_string(),
            max_message_bytes: None,
        }));
        let config = device_config_from(&rpmsg, &sim(250, 100, 2)).unwrap();
        assert!(config.protocol == DeviceProtocol::Udp);
        assert_eq!((config.address.as_str(), config.port), ("127.0.0.1", 7950));

        let mut line = rpmsg.clone();
        line.endpoint =
            tcsprotocol::graph::reach::reach_of(&tcsprotocol::graph::Node {
                name: "DH7".to_string(),
                node_type: "hdlc".to_string(),
                group: None,
                attributes: [
                    ("interface", "hdlc0"),
                    ("standard", "v35"),
                    ("clock_type", "external"),
                ]
                .into_iter()
                .map(|(k, v)| (k.to_string(), tcsprotocol::Scalar::of(v)))
                .collect(),
            })
            .expect("an hdlc node")
            .endpoint;
        assert!(device_config_from(&line, &sim(250, 100, 2)).is_ok());
        line.sim_address = None;
        assert!(device_config_from(&line, &sim(250, 100, 2)).is_err());

        // Discrete lines are answered for there in their own datagrams, as
        // lines and not as a stream of bytes.
        let lines = on(EndpointConfig::Gpio(tcsprotocol::GpioConfig {
            kind: tcsprotocol::node::device::gpio::Kind::Inout,
            path: "/dev/gpiochip1".to_string(),
            inputs: Vec::new(),
            outputs: vec![4],
            bias: tcsprotocol::Bias::None,
            debounce: None,
            state_interval: Some(tcsos::time::Duration::from_secs(1)),
            sim_address: None,
        }));
        let config = device_config_from(&lines, &sim(250, 100, 2)).unwrap();
        assert!(config.protocol == DeviceProtocol::GpioUdp);
        assert_eq!((config.address.as_str(), config.port), ("127.0.0.1", 7950));
        assert_eq!(config.gpio_lines, vec![4]);
    }

    /// A triggered device the simulator cannot be the asked end of is
    /// refused by name, rather than simulated as one that answers nothing.
    ///
    /// Two kinds cannot hear a request. Tcspecial opens a device file and
    /// reads it, so there is nothing for the simulator to be written to; and
    /// an I2C master's own read is the trigger, which a second master on the
    /// bus cannot see. A device that answered nothing would look exactly like a
    /// handler whose polling had stopped working, which is the confusion
    /// worth refusing.
    #[test]
    fn a_triggered_device_the_simulator_cannot_hear_is_refused() {
        let triggered = |name: &str, endpoint: EndpointConfig| DHConfig {
            role: None,
            part: None,
            name: DHName::new(name),
            endpoint,
            packet_size: 4,
            oc: None,
            ground: None,
            mode: DHMode::Triggered {
                trigger: b"READ".to_vec(),
                interval: Duration::from_millis(500),
            },
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };

        let deaf = [
            (
                "DH12",
                EndpointConfig::DeviceFile(DeviceFileConfig {
                    path: "/dev/urandom".to_string(),
                }),
                "device",
            ),
            (
                "DH13",
                EndpointConfig::I2c(I2cConfig {
                    bus: "/tmp/i2c-sim".to_string(),
                    address: 0x48,
                    ten_bit: false,
                    pec: false,
                    setup: Vec::new(),
                    reads: Vec::new(),
                }),
                "bus",
            ),
        ];

        for (name, endpoint, what) in deaf {
            let e = match device_config_from(
                &triggered(name, endpoint),
                &sim(0, 0, 4),
            ) {
                Ok(_) => {
                    panic!("{name}: the simulator cannot be asked on a {what}")
                }
                Err(e) => e,
            };
            assert!(
                e.contains(name) && e.contains(what),
                "the refusal says neither which handler nor why: {e}"
            );
        }
    }

    /// A triggered device of a kind that can hear one is simulated, and the
    /// simulator is told which kind it is.
    #[test]
    fn a_triggered_device_reaches_the_simulator_as_triggered() {
        let dh = DHConfig {
            role: None,
            part: None,
            name: DHName::new("DH14"),
            endpoint: EndpointConfig::Network(NetworkConfig {
                protocol: NetworkProtocol::Tcp,
                address: "localhost".to_string(),
                port: 5000,
            }),
            packet_size: 8,
            oc: None,
            ground: None,
            mode: DHMode::Triggered {
                trigger: b"READ\r".to_vec(),
                interval: Duration::from_millis(500),
            },
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };

        let config = device_config_from(&dh, &sim(0, 100, 2))
            .expect("a stream can be asked");
        assert!(
            config.triggered,
            "the simulator was not told to wait to be asked"
        );
        // What to send and how often are tcspecial's, and do not come this
        // way at all: the simulator only has to answer.
        assert_eq!(config.packet_interval_ms.load(Ordering::SeqCst), 0);
    }

    /// A Unix socket of either flavour becomes a device at its path, which
    /// leaves nothing the simulator refuses.
    ///
    /// It used to be refused, and was the last thing that was: not for want of
    /// anything to be -- a socket is a socket -- but because nobody had
    /// written it. Which end binds the path still differs by protocol, and
    /// that is device_unix's business rather than this one's; what reaches it
    /// from here is the path and the protocol.
    #[test]
    fn a_unix_socket_becomes_a_device_at_its_path() {
        for (protocol, expected) in [
            (NetworkProtocol::UnixStream, DeviceProtocol::UnixStream),
            (NetworkProtocol::UnixDgram, DeviceProtocol::UnixDgram),
        ] {
            let dh = DHConfig {
                role: None,
                part: None,
                name: DHName::new("DH8"),
                endpoint: EndpointConfig::Network(NetworkConfig {
                    protocol,
                    address: "/tmp/dh8.sock".to_string(),
                    port: 0,
                }),
                packet_size: 4,
                oc: None,
                ground: None,
                mode: Default::default(),
                stale_interval: None,
                sends_from: None,
                sim_address: None,
                driven: false,
            };

            let config = device_config_from(&dh, &sim(250, 250, 4))
                .expect("a socket is simulable");
            assert!(config.protocol == expected, "{protocol:?}");
            assert_eq!(config.address, "/tmp/dh8.sock");
            // A Unix socket is named by a path, so its port means nothing.
            assert_eq!(config.port, 0);
        }
    }

    /// A serial line is a kind the simulator can be: it becomes a device at
    /// the path the handler was told to open, which the simulator makes lead
    /// to a pty of its own.
    #[test]
    fn a_serial_line_becomes_a_device_at_the_configured_path() {
        let dh = DHConfig {
            role: None,
            part: None,
            name: DHName::new("DH9"),
            endpoint: EndpointConfig::Serial(SerialConfig {
                path: "/tmp/ttyS0".to_string(),
                datarate: 9600,
                parity: tcsprotocol::Parity::None,
                stop_bits: StopBits::One,
                byte_length: 8,
                rs485: None,
            }),
            packet_size: 4,
            oc: None,
            ground: None,
            mode: Default::default(),
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };

        let config = device_config_from(&dh, &sim(250, 100, 2))
            .expect("a line is simulable");
        assert!(config.protocol == DeviceProtocol::Serial);
        assert_eq!(config.address, "/tmp/ttyS0");
        // The line's terms are not the simulator's business: a pty takes a
        // data rate and ignores it, and what the handler sets is between the
        // handler and the kernel.
        assert_eq!(config.packet_size.load(Ordering::SeqCst), 4);
        assert_eq!(config.segment_size.load(Ordering::SeqCst), 2);
    }

    /// A chip on an I2C bus becomes a simulated device at the bus the
    /// handler was told to open, carrying the address on it.
    ///
    /// The address is not the port -- a bus has no port -- and not the
    /// address, which for a bus is the bus itself. It is the one thing about
    /// an I2C device that neither of the other two fields could hold, and
    /// losing it would have the simulator filling the registers of whichever
    /// chip the bus was last pointed at.
    #[test]
    fn an_i2c_device_becomes_a_device_on_its_bus_at_its_address() {
        let dh = DHConfig {
            role: None,
            part: None,
            name: DHName::new("DH10"),
            endpoint: EndpointConfig::I2c(I2cConfig {
                bus: "/tmp/i2c-sim".to_string(),
                address: 0x48,
                ten_bit: false,
                pec: false,
                setup: Vec::new(),
                reads: Vec::new(),
            }),
            packet_size: 8,
            oc: None,
            ground: None,
            mode: Default::default(),
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };

        let config = device_config_from(&dh, &sim(250, 100, 2))
            .expect("a bus is simulable");
        assert!(config.protocol == DeviceProtocol::I2c);
        assert_eq!(config.address, "/tmp/i2c-sim");
        assert_eq!(config.bus_address, 0x48);
        assert_eq!(config.port, 0, "a bus has no port");
    }

    /// A SPI peripheral becomes a device at the configured path too, which
    /// leaves no kind of endpoint the simulator refuses.
    ///
    /// It is not the same quality of simulation as the others, and the file for
    /// it says so: a pty carries a peripheral's bytes and has none of its
    /// clocking. With the Unix sockets above, nothing is refused here any
    /// more -- which puts the burden on each kind's own file to say what its
    /// simulated device is and is not.
    #[test]
    fn a_spi_peripheral_becomes_a_device_at_the_configured_path() {
        let dh = DHConfig {
            role: None,
            part: None,
            name: DHName::new("DH11"),
            endpoint: EndpointConfig::Spi(SpiConfig {
                path: "/tmp/spidev0.0".to_string(),
                max_speed: 1_000_000,
                mode: SpiMode::Mode0,
                bits_per_word: 8,
                bit_order: BitOrder::MsbFirst,
                cs_active: CsActive::Low,
            }),
            packet_size: 8,
            oc: None,
            ground: None,
            mode: Default::default(),
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        };

        let config = device_config_from(&dh, &sim(250, 100, 2))
            .expect("a peripheral is simulated");
        assert!(config.protocol == DeviceProtocol::Spi);
        assert_eq!(config.address, "/tmp/spidev0.0");
        // None of the clocking comes this way: there is nothing at the other
        // end of a pty for it to be applied to.
        assert_eq!(config.port, 0);
        assert_eq!(config.bus_address, 0);
    }
}
