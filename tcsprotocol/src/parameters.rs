//! What a device set says about one device, as a window shows it.
//!
//! Both GUIs have a button per device that shows this. They read the same
//! two files -- the device configuration and the simulator configuration
//! beside it -- so there is one description of what those files said, and the
//! two windows cannot come to describe the same device differently.
//!
//! Every value here was read from a file. Nothing is a run-time measurement:
//! what a device has actually done is on the panel itself, and mixing the
//! two would leave no way to tell a configured value from an observed one.
//! A value a file did not state is shown as what the program will use instead,
//! marked as a default rather than passed off as a statement.

use std::fmt::Write;

use crate::sim_config::ResolvedSim;
use crate::{DHConfig, DHMode, EndpointConfig, NetworkProtocol};

/// Describes the parameters of one device, a line each.
///
/// # Arguments
///
/// * `dh`  - The device, as the configuration settled it.
/// * `sim` - What the simulator configuration settled for this device, where
///           the program has it. Tcs-sim always does; tcs-moc reads the file if
///           it is there, and says plainly when it is not rather than leaving
///           the simulation half of the set unexplained.
///
/// # Returns
///
/// The text, one parameter a line.
pub fn device_parameters(dh: &DHConfig, sim: Option<&ResolvedSim>) -> String {
    let mut out = String::new();

    // From the device configuration: what the device is and how it is
    // reached. This half is flight configuration -- tcspecial serves it and
    // the ground controls it -- which is why it is first.
    let _ = writeln!(out, "From the device configuration");
    let _ = writeln!(out, "  name             {}", dh.name.0);
    let _ =
        writeln!(out, "  type             {}", dh.endpoint.kind().spelling());
    endpoint_parameters(&mut out, &dh.endpoint);
    let _ = writeln!(out, "  packet_size      {} bytes", dh.packet_size);

    match &dh.oc {
        Some(oc) => {
            let _ = writeln!(out, "  oc_address       {}", oc.address);
            let _ = writeln!(out, "  oc_port          {}", oc.port);
        }
        // A handler cannot be started without one, so its absence is worth a
        // line of its own rather than two lines missing.
        None => {
            let _ = writeln!(
                out,
                "  oc_address       none stated, so it cannot be started"
            );
        }
    }

    match &dh.mode {
        DHMode::Periodic => {
            let _ = writeln!(
                out,
                "  mode             periodic, so it sends on its own"
            );
        }
        DHMode::Triggered { trigger, interval } => {
            let _ = writeln!(
                out,
                "  mode             triggered, so it answers requests"
            );
            // As a file could have written it: a trigger is bytes, and the
            // notation every trigger can be written in is hexadecimal.
            let _ = writeln!(
                out,
                "  trigger          {}",
                crate::trigger::trigger_as_written(trigger)
            );
            let _ = writeln!(
                out,
                "  packet_interval  {} ms, the rate its trigger goes out at",
                interval.as_millis()
            );
        }
    }

    // How long the ground waits for this device's data before saying so.
    // Read by the ground and by nothing aboard, which is why it says where it
    // is read: a line in this list is otherwise taken for something tcspecial
    // acts on.
    match dh.stale_interval.map(|d| d.as_millis()) {
        Some(ms) => {
            let _ = writeln!(
                out,
                "  stale_interval   {ms} ms, after which the ground calls its \
                 data stale"
            );
        }
        None => {
            let _ = writeln!(
                out,
                "  stale_interval   none stated, so the ground does not judge \
                 its data"
            );
        }
    }

    // And from the simulator configuration: how this device behaves when
    // tcs-sim simulates it. None of it reaches tcspecial.
    let _ = writeln!(out);
    match sim {
        Some(sim) => simulator_parameters(&mut out, dh, sim),
        None => {
            let _ = writeln!(out, "From the simulator configuration");
            let _ = writeln!(
                out,
                "  not read by this program, so what a simulated device does \
                 is not shown here"
            );
        }
    }

    out
}

/// Writes the attributes that belong to this kind of endpoint and to no
/// other.
///
/// # Arguments
///
/// * `out`      - Where the lines are written.
/// * `endpoint` - The endpoint described.
fn endpoint_parameters(out: &mut String, endpoint: &EndpointConfig) {
    match endpoint {
        EndpointConfig::Network(net) => {
            let _ =
                writeln!(out, "  protocol         {}", net.protocol.spelling());
            match net.protocol {
                // A Unix socket is named by a path, and its port means
                // nothing: shown as the address it is, not as a port of zero.
                NetworkProtocol::UnixStream | NetworkProtocol::UnixDgram => {
                    let _ = writeln!(
                        out,
                        "  address          {} (a socket path)",
                        net.address
                    );
                }
                NetworkProtocol::Tcp | NetworkProtocol::Udp => {
                    let _ = writeln!(out, "  address          {}", net.address);
                    let _ = writeln!(out, "  port             {}", net.port);
                }
                // An IP protocol has no ports: the number takes its place.
                NetworkProtocol::Raw(protocol) => {
                    let _ = writeln!(out, "  address          {}", net.address);
                    let _ = writeln!(out, "  ip_protocol      {protocol}");
                }
            }
        }
        EndpointConfig::DeviceFile(device) => {
            let _ = writeln!(out, "  path             {}", device.path);
        }
        EndpointConfig::Serial(serial) => {
            let _ = writeln!(out, "  path             {}", serial.path);
            let _ =
                writeln!(out, "  datarate         {} bit/s", serial.datarate);
            let _ = writeln!(
                out,
                "  byte_length      {} data bits",
                serial.byte_length
            );
            let _ = writeln!(out, "  stop_bits        {}", serial.stop_bits);
            let _ = writeln!(out, "  parity           {}", serial.parity);

            // The electrical layer under a start-stop line. Shown only where
            // the line is a two-wire bus: a panel is read for what a device
            // is, and three lines saying a line is not an RS-485 bus would
            // say it of every line there is.
            if let Some(rs485) = serial.rs485 {
                let _ =
                    writeln!(out, "  rs485            yes, a half-duplex bus");
                let _ = writeln!(
                    out,
                    "  rs485_rts_on_send {}, while sending",
                    if rs485.rts_on_send { "high" } else { "low" }
                );
                let _ = writeln!(
                    out,
                    "  rs485 turnaround {} ms before, {} ms after",
                    rs485.delay_before_send.as_millis(),
                    rs485.delay_after_send.as_millis()
                );
            }
        }
        EndpointConfig::Gpio(gpio) => {
            let _ = writeln!(out, "  path             {}", gpio.path);
            let offsets = |lines: &[u32]| {
                lines
                    .iter()
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            if !gpio.inputs.is_empty() {
                let _ = writeln!(
                    out,
                    "  watched lines    {}",
                    offsets(&gpio.inputs)
                );
            }
            if !gpio.outputs.is_empty() {
                let _ = writeln!(
                    out,
                    "  driven lines     {}",
                    offsets(&gpio.outputs)
                );
            }
            if let Some(every) = gpio.state_interval {
                let _ = writeln!(
                    out,
                    "  state_interval   {} ms, what every line is",
                    every.as_millis()
                );
            }
            let _ = writeln!(
                out,
                "  bias             {}",
                match gpio.bias {
                    crate::Bias::None => "none, so the board holds them",
                    crate::Bias::PullUp => "pull_up",
                    crate::Bias::PullDown => "pull_down",
                }
            );
            match gpio.debounce {
                Some(steady) => {
                    let _ = writeln!(
                        out,
                        "  debounce         {} us",
                        steady.as_micros()
                    );
                }
                None => {
                    let _ = writeln!(
                        out,
                        "  debounce         none, so every change is an event"
                    );
                }
            }
        }
        EndpointConfig::Rpmsg(rpmsg) => {
            let _ = writeln!(out, "  path             {}", rpmsg.path);
            let _ = writeln!(out, "  service          {}", rpmsg.service);
            let _ = writeln!(
                out,
                "  max_message_bytes {} bytes{}",
                crate::node::device::rpmsg::message_bytes(
                    rpmsg.max_message_bytes
                ),
                match rpmsg.max_message_bytes {
                    Some(_) => "",
                    None => ", which is what the usual transport leaves",
                }
            );
        }
        // A path and nothing else: which channels are enabled and how fast
        // the device samples are set through sysfs by whoever brought the
        // sensor up, so a device says neither.
        EndpointConfig::Iio(iio) => {
            let _ = writeln!(out, "  path             {}", iio.path);
        }
        // A path and the axes read from it, each with the range the device
        // must state.
        EndpointConfig::Evdev(evdev) => {
            let _ = writeln!(out, "  path             {}", evdev.path);
            for axis in &evdev.axes {
                let _ = writeln!(
                    out,
                    "  axis             {} from {} to {}",
                    axis.name(),
                    axis.minimum,
                    axis.maximum
                );
            }
        }
        EndpointConfig::Phc(phc) => {
            let _ = writeln!(out, "  path             {}", phc.path);
        }
        EndpointConfig::Usb(usb) => {
            let _ = writeln!(
                out,
                "  device           {}",
                crate::node::device::usb::named(usb)
            );
            let address = |a: Option<u8>| match a {
                Some(a) => format!("{a:#04x}"),
                None => "none".to_string(),
            };
            let _ = writeln!(
                out,
                "  USB endpoints    in {}, out {}",
                address(usb.in_endpoint),
                address(usb.out_endpoint)
            );
        }
        EndpointConfig::Bluetooth(bt) => {
            let _ = writeln!(
                out,
                "  device           {}",
                crate::node::device::bluetooth::named(bt)
            );
            let _ = writeln!(
                out,
                "  value            {}",
                if bt.notify { "notified" } else { "read" }
            );
        }
        EndpointConfig::V4l2(v4l2) => {
            let _ = writeln!(out, "  path             {}", v4l2.path);
            let _ = writeln!(
                out,
                "  frame            {} by {} {}, {} buffers",
                v4l2.width, v4l2.height, v4l2.pixel_format, v4l2.buffers
            );
        }
        // A synchronous line, whose terms are the two halves the kernel takes:
        // the port's wiring and clock, and the framing on the wire.
        EndpointConfig::Hdlc(hdlc) => {
            let _ = writeln!(out, "  interface        {}", hdlc.interface);
            let _ = writeln!(out, "  standard         {}", hdlc.standard);
            let _ = writeln!(
                out,
                "  clock_type       {}, so the clock is {}",
                hdlc.clock_type,
                if hdlc.clock_type.is_ours() {
                    "this end's"
                } else {
                    "the far end's"
                }
            );
            match hdlc.clock_rate {
                Some(rate) => {
                    let _ = writeln!(
                        out,
                        "  clock_rate       {rate} bit/s, generated here"
                    );
                }
                None => {
                    let _ = writeln!(
                        out,
                        "  clock_rate       none, the far end's clock being \
                         whatever the far end makes it"
                    );
                }
            }
            let _ = writeln!(out, "  encoding         {}", hdlc.encoding);
            let _ = writeln!(
                out,
                "  frame_check      {}{}",
                hdlc.frame_check,
                if hdlc.frame_check == crate::FrameCheck::None {
                    ", so a frame carries no check of its own"
                } else {
                    ""
                }
            );
            let _ = writeln!(
                out,
                "  loopback         {}",
                if hdlc.loopback { "yes" } else { "no" }
            );
        }
        EndpointConfig::Can(can) => {
            let _ = writeln!(out, "  interface        {}", can.interface);
            let _ = writeln!(
                out,
                "  can_id           {:#x}, {}",
                can.can_id,
                if crate::node::device::can::is_extended(can.can_id) {
                    "extended"
                } else {
                    "base"
                }
            );
            let _ = writeln!(
                out,
                "  can_fd           {}, so a frame carries up to {} bytes",
                if can.fd { "yes" } else { "no" },
                crate::node::device::can::frame_bytes(can.fd)
            );
            let _ = writeln!(
                out,
                "  loopback         {}",
                if can.loopback { "yes" } else { "no" }
            );
        }
        EndpointConfig::I2c(i2c) | EndpointConfig::I2cTmass(i2c) => {
            let _ = writeln!(out, "  bus              {}", i2c.bus);
            let _ = writeln!(out, "  address          {:#04X}", i2c.address);
            let _ = writeln!(
                out,
                "  ten_bit          {}",
                if i2c.ten_bit { "yes" } else { "no" }
            );
            let _ = writeln!(
                out,
                "  pec              {}",
                if i2c.pec { "yes" } else { "no" }
            );
        }
        EndpointConfig::Spi(spi) | EndpointConfig::SpiTmass(spi) => {
            let _ = writeln!(out, "  path             {}", spi.path);
            let _ = writeln!(out, "  max_speed        {} Hz", spi.max_speed);
            let _ = writeln!(out, "  mode             {}", spi.mode);
            let _ = writeln!(out, "  bits_per_word    {}", spi.bits_per_word);
            let _ = writeln!(
                out,
                "  bit_order        {}",
                match spi.bit_order {
                    crate::BitOrder::MsbFirst => "most significant first",
                    crate::BitOrder::LsbFirst => "least significant first",
                }
            );
            let _ = writeln!(
                out,
                "  cs_active        {}",
                match spi.cs_active {
                    crate::CsActive::Low => "low",
                    crate::CsActive::High => "high",
                }
            );
        }
    }
}

/// Writes what the simulator configuration settled for this device.
///
/// # Arguments
///
/// * `out` - Where the lines are written.
/// * `dh`  - The device, whose packet size a segment is weighed against.
/// * `sim` - What the simulator configuration settled for it.
fn simulator_parameters(out: &mut String, dh: &DHConfig, sim: &ResolvedSim) {
    let _ = writeln!(out, "From the simulator configuration");

    if sim.triggered {
        // A triggered device has no rate of its own, and the file may not
        // state one: the interval that governs it is the trigger interval
        // above, which is flight behaviour.
        let _ = writeln!(
            out,
            "  packet_interval  none, this device answering requests rather \
             than sending on its own"
        );
    } else {
        let _ = writeln!(
            out,
            "  packet_interval  {} ms{}",
            sim.packet_interval.as_millis(),
            if sim.packet_interval.is_zero() {
                ", as fast as the device can be driven"
            } else {
                ""
            }
        );
    }

    let _ = writeln!(
        out,
        "  segment_interval {} ms",
        sim.segment_interval.as_millis()
    );
    if let Some(polled) = sim.polling_interval {
        let _ = writeln!(
            out,
            "  polling_interval {} ms, how often what the vehicle drives or \
             writes is read",
            polled.as_millis()
        );
    }
    // A segment is a piece of a packet: equal to the packet is one piece, and
    // larger than the packet is a pair that cannot be sent -- which tcs-sim
    // will not start, so it is said here rather than left to be found by a
    // button that does nothing.
    let _ = writeln!(
        out,
        "  segment_size     {} bytes{}",
        sim.segment_size,
        match (sim.segment_size as usize).cmp(&dh.packet_size) {
            std::cmp::Ordering::Equal => ", so a packet goes whole",
            std::cmp::Ordering::Greater =>
                ", which is larger than the packet and so cannot be sent",
            std::cmp::Ordering::Less => "",
        }
    );

    // The socket this device answers from, where the file asks for one. Not
    // where the device is -- that is the device configuration's line above
    // -- but the other end of the same link.
    // Written as the file writes it, host and port together; a path, for a
    // Unix socket, has no port to give.
    let host = |address: &str| match address.contains(':') {
        true => format!("[{address}]"),
        false => address.to_string(),
    };
    let own = match (sim.own_address.as_deref(), sim.own_port) {
        (None, None) => None,
        (Some(address), Some(port)) => {
            Some(format!("{}:{port}", host(address)))
        }
        (Some(path), None) if path.contains('/') => Some(path.to_string()),
        (Some(address), None) => {
            Some(format!("{address}, the port whichever the system gives"))
        }
        (None, Some(port)) => Some(format!("0.0.0.0:{port}")),
    };
    if let Some(own) = own {
        let _ = writeln!(out, "  own_address  {own}");
    }

    let faults = &sim.faults;
    if !faults.any() {
        let _ = writeln!(out, "  faults           none, so the device works");
        return;
    }

    let _ = writeln!(out, "  faults");
    for (what, value, unit) in [
        (
            "drop_percent",
            u64::from(faults.drop_percent),
            "% of packets",
        ),
        (
            "corrupt_percent",
            u64::from(faults.corrupt_percent),
            "% of packets",
        ),
        (
            "truncate_percent",
            u64::from(faults.truncate_percent),
            "% of packets",
        ),
        (
            "jitter",
            faults.jitter.as_millis() as u64,
            " ms late at most",
        ),
        ("silent_after", faults.silent_after, " packets"),
        ("close_after", faults.close_after, " packets"),
        (
            "ignore_trigger_percent",
            u64::from(faults.ignore_trigger_percent),
            "% of requests",
        ),
    ] {
        // Only what was asked for: a list of six noughts and one value says
        // less about what this device does than the one value does.
        if value != 0 {
            let _ = writeln!(out, "    {what:<22} {value}{unit}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim_config::SimConfigFile;
    use crate::{
        ConfigFormat, DHName, DeviceFileConfig, I2cConfig, NetworkConfig,
        SpiConfig,
    };
    use tcsos::time::Duration;

    /// Makes a periodic UDP device of 12-byte packets.
    ///
    /// # Arguments
    ///
    /// * `name` - The device's name.
    ///
    /// # Returns
    ///
    /// The device.
    fn udp(name: &str) -> DHConfig {
        DHConfig {
            part: None,
            role: None,
            name: DHName::new(name),
            endpoint: EndpointConfig::Network(NetworkConfig {
                protocol: NetworkProtocol::Udp,
                address: "localhost".to_string(),
                port: 5002,
            }),
            packet_size: 12,
            oc: Some(NetworkConfig {
                protocol: NetworkProtocol::Udp,
                address: "127.0.0.1".to_string(),
                port: 6002,
            }),
            ground: None,
            mode: DHMode::Periodic,
            stale_interval: None,
            sends_from: None,
            sim_address: None,
            driven: false,
        }
    }

    /// Settles a simulator file for one device.
    ///
    /// # Arguments
    ///
    /// * `text` - The simulator file, in YAML.
    /// * `dh`   - The device it simulates.
    ///
    /// # Returns
    ///
    /// What the file settled for the device.
    ///
    /// # Panics
    ///
    /// If the file does not parse or does not fit the device.
    fn settled(text: &str, dh: &DHConfig) -> ResolvedSim {
        let file =
            SimConfigFile::parse(text, ConfigFormat::Yaml).expect("parses");
        file.resolve(std::slice::from_ref(dh))
            .expect("fits the device")
            .remove(0)
    }

    /// Every value either file stated is shown, and said to come from the
    /// file it came from.
    ///
    /// The two halves are what the window has to keep apart: one is flight
    /// configuration, which tcspecial serves and the ground controls, and the
    /// other is how a simulated device behaves and reaches no spacecraft. A
    /// list that mixed them would have someone reading a drop percentage as
    /// something a device does.
    #[test]
    fn both_files_are_shown_and_told_apart() {
        let dh = udp("DH2");
        let sim = settled(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH2\n        \
             packet_interval: 500 ms\n        \
             protocol: udp\n        \
             segment_interval: 40 ms\n        \
             segment_size: 5\n        \
             simulate: true\n",
            &dh,
        );

        let shown = device_parameters(&dh, Some(&sim));

        for said in [
            "From the device configuration",
            "name             DH2",
            "type             network",
            "protocol         udp",
            "address          localhost",
            "port             5002",
            "packet_size      12 bytes",
            "oc_address       127.0.0.1",
            "oc_port          6002",
            "mode             periodic",
            "From the simulator configuration",
            "packet_interval  500 ms",
            "segment_interval 40 ms",
            "segment_size     5 bytes",
            "faults           none",
        ] {
            assert!(shown.contains(said), "{said:?} is missing from:\n{shown}");
        }

        // The simulator's half is below the device's, and each value is
        // under the heading of the file it was read from.
        let device_half = shown.find("From the device configuration").unwrap();
        let sim_half = shown.find("From the simulator configuration").unwrap();
        assert!(device_half < sim_half);
        assert!(
            shown.find("packet_size").unwrap() < sim_half,
            "the packet size is the tcspecial configuration's"
        );
        assert!(
            shown.find("segment_size").unwrap() > sim_half,
            "the segment size is the simulator file's"
        );
    }

    /// A program that has not read the simulator file says so.
    ///
    /// Tcs-moc controls devices and does not simulate them, so the file may
    /// not be there to read. Showing the device half alone would leave the
    /// other half looking like a set that stated nothing.
    #[test]
    fn a_missing_simulator_configuration_is_said_to_be_missing() {
        let shown = device_parameters(&udp("DH2"), None);
        assert!(shown.contains("From the device configuration"));
        assert!(
            shown.contains("From the simulator configuration")
                && shown.contains("not read by this program"),
            "{shown}"
        );
        assert!(
            !shown.contains("packet_interval"),
            "a file that was not read states no interval:\n{shown}"
        );
    }

    /// A triggered device's two halves say where its timing comes from.
    #[test]
    fn a_triggered_device_shows_the_trigger_and_no_interval() {
        let mut dh = udp("DH0");
        dh.endpoint = EndpointConfig::Network(NetworkConfig {
            protocol: NetworkProtocol::Tcp,
            address: "localhost".to_string(),
            port: 5000,
        });
        dh.mode = DHMode::Triggered {
            trigger: b"READ\r".to_vec(),
            interval: Duration::from_millis(500),
        };

        let sim = settled(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH0\n        \
             protocol: tcp\n        \
             simulate: true\n",
            &dh,
        );
        let shown = device_parameters(&dh, Some(&sim));

        assert!(shown.contains("mode             triggered"), "{shown}");
        // The bytes, in the notation every trigger can be written in: a
        // trigger whose carriage return was shown as a line break would read
        // as two triggers.
        assert!(shown.contains("trigger          \"READ\\r\""), "{shown}");
        // The rate its trigger goes out at, which is this file's to state.
        assert!(
            shown.contains(
                "packet_interval  500 ms, the rate its trigger goes out at"
            ),
            "{shown}"
        );
        // And the simulator file states no rate for such a device at all.
        assert!(
            shown.contains("packet_interval  none"),
            "a triggered device has no rate of its own in the simulator \
             file:\n{shown}"
        );
    }

    /// The faults a file asked for are listed, and the ones it did not are
    /// not.
    #[test]
    fn only_the_faults_that_were_asked_for_are_listed() {
        let dh = udp("DH2");
        let sim = settled(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH2\n        \
             drop_percent: 10\n        \
             jitter: 25 ms\n        \
             packet_interval: 100 ms\n        \
             protocol: udp\n        \
             simulate: true\n",
            &dh,
        );

        let shown = device_parameters(&dh, Some(&sim));
        assert!(
            shown.contains("drop_percent           10% of packets"),
            "{shown}"
        );
        assert!(
            shown.contains("jitter                 25 ms late at most"),
            "{shown}"
        );
        assert!(
            !shown.contains("corrupt_percent")
                && !shown.contains("silent_after"),
            "a fault nobody asked for is not worth a line of nought:\n{shown}"
        );
        assert!(!shown.contains("faults           none"), "{shown}");
    }

    /// Each kind of endpoint shows the attributes that belong to it.
    ///
    /// A line, a bus and a peripheral are the ones worth checking: each
    /// carries terms -- a baud rate, a slave address, a clock mode -- that
    /// nothing else in the window shows.
    #[test]
    fn every_kind_shows_what_belongs_to_it() {
        let mut dh = udp("DH0");
        dh.oc = None;

        dh.endpoint = EndpointConfig::DeviceFile(DeviceFileConfig {
            path: "/dev/urandom".to_string(),
        });
        let shown = device_parameters(&dh, None);
        assert!(shown.contains("type             device"), "{shown}");
        assert!(shown.contains("path             /dev/urandom"), "{shown}");
        assert!(
            shown.contains("oc_address       none stated"),
            "a handler with no OC address cannot be started, which is worth \
             saying:\n{shown}"
        );
        assert!(
            !shown.contains("protocol") && !shown.contains("port "),
            "a device is not reached by a protocol or a port:\n{shown}"
        );

        dh.endpoint = EndpointConfig::I2c(I2cConfig {
            bus: "/dev/i2c-1".to_string(),
            address: 0x48,
            ten_bit: false,
            pec: true,
            setup: Vec::new(),
            reads: Vec::new(),
        });
        let shown = device_parameters(&dh, None);
        assert!(shown.contains("bus              /dev/i2c-1"), "{shown}");
        assert!(shown.contains("address          0x48"), "{shown}");
        assert!(shown.contains("pec              yes"), "{shown}");
        assert!(shown.contains("ten_bit          no"), "{shown}");

        dh.endpoint = EndpointConfig::Spi(SpiConfig {
            path: "/dev/spidev0.0".to_string(),
            max_speed: 500_000,
            mode: crate::SpiMode::Mode0,
            bits_per_word: 8,
            bit_order: crate::BitOrder::MsbFirst,
            cs_active: crate::CsActive::Low,
        });
        let shown = device_parameters(&dh, None);
        assert!(shown.contains("max_speed        500000 Hz"), "{shown}");
        assert!(shown.contains("bits_per_word    8"), "{shown}");
        assert!(
            shown.contains("bit_order        most significant first"),
            "{shown}"
        );
        assert!(shown.contains("cs_active        low"), "{shown}");

        // A socket named by a path shows the path and no port, the port a
        // tcspecial configuration gives it meaning nothing.
        dh.endpoint = EndpointConfig::Network(NetworkConfig {
            protocol: NetworkProtocol::UnixStream,
            address: "/tmp/dh.sock".to_string(),
            port: 0,
        });
        let shown = device_parameters(&dh, None);
        assert!(
            shown.contains("address          /tmp/dh.sock (a socket path)"),
            "{shown}"
        );
        assert!(!shown.contains("port             0"), "{shown}");
    }

    /// Nothing here is a measurement.
    ///
    /// What a device has actually done is on the panel; this is what the
    /// files said. A list that mixed the two would leave no way to tell a
    /// configured value from an observed one.
    #[test]
    fn nothing_shown_is_a_measurement() {
        let dh = udp("DH2");
        let sim = settled(
            "simulated_devices:\n  \
             - type network:\n      \
             - device: DH2\n        \
             packet_interval: 100 ms\n        \
             protocol: udp\n        \
             simulate: true\n",
            &dh,
        );
        let shown = device_parameters(&dh, Some(&sim));
        for counted in ["packets_sent", "bytes_sent", "Last sent", "Sent:"] {
            assert!(
                !shown.contains(counted),
                "{counted:?} is a measurement, not a parameter:\n{shown}"
            );
        }
    }
}
