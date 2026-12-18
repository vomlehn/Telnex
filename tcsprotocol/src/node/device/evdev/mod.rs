//! An evdev device: a hand controller's absolute axes, read as a sample.
//!
//! A hand controller -- a joystick, a crewed rover's drive stick, a pilot's
//! throttle -- is an input device in Linux, and its driver, whether USB,
//! Bluetooth or a GPIO-wired panel, gives an event device,
//! `/dev/input/eventN`, which the same reads serve for every one of them. An
//! `evdev` node reads its absolute axes: the stick's place within a range the
//! driver states. See "Evdev Devices: a Joystick" in
//! `docs/tcspecial-design.rst`.
//!
//! Called `evdev`, the kernel's name for the interface, and not `input`,
//! which a vote's inputs and a `gpio_in`'s lines already mean.
//!
//! Its terms are its `axes`, a record list: each axis by its Linux name, and
//! the `minimum` and `maximum` the device must state for it. A reading is
//! each axis's value now, a signed 32-bit number, most significant byte
//! first, in the order of `axes`: four bytes an axis, so it states no
//! `read_size`. It is a sample, like a register's, and not a queue of
//! events: a reading cannot fall behind the stick, and a stick held still
//! still gives a reading.
//!
//! The range is checked when the device is opened, because the conversion
//! node after the device is written for a range: a stick with another one
//! would turn a full deflection into the wrong number with nothing to say
//! so. Each axis states its own, so an axis from 0 to 100 sits beside one
//! from -100 to 100.
//!
//! Only read: nothing is written to the device, so force feedback and
//! lights are not supported, and buttons are not read.

use serde::{Deserialize, Serialize};

use crate::endpoint_config::{
    reject_foreign_fields, reject_stream, EndpointConfigResult, GroupKind,
    LinkTerms,
};

/// The absolute axes an `evdev` node may name, by their Linux names, with
/// their codes, from `linux/input-event-codes.h`: `ABS_X` to `ABS_MISC`, in
/// the order of their codes.
///
/// The multi-touch axes above `ABS_MISC` are left out: each is a slot's
/// value, which changes meaning with the slot selected, and so is not one
/// number a reading can carry.
pub const AXES: &[(&str, u16)] = &[
    ("ABS_X", 0x00),
    ("ABS_Y", 0x01),
    ("ABS_Z", 0x02),
    ("ABS_RX", 0x03),
    ("ABS_RY", 0x04),
    ("ABS_RZ", 0x05),
    ("ABS_THROTTLE", 0x06),
    ("ABS_RUDDER", 0x07),
    ("ABS_WHEEL", 0x08),
    ("ABS_GAS", 0x09),
    ("ABS_BRAKE", 0x0a),
    ("ABS_HAT0X", 0x10),
    ("ABS_HAT0Y", 0x11),
    ("ABS_HAT1X", 0x12),
    ("ABS_HAT1Y", 0x13),
    ("ABS_HAT2X", 0x14),
    ("ABS_HAT2Y", 0x15),
    ("ABS_HAT3X", 0x16),
    ("ABS_HAT3Y", 0x17),
    ("ABS_PRESSURE", 0x18),
    ("ABS_DISTANCE", 0x19),
    ("ABS_TILT_X", 0x1a),
    ("ABS_TILT_Y", 0x1b),
    ("ABS_TOOL_WIDTH", 0x1c),
    ("ABS_VOLUME", 0x20),
    ("ABS_PROFILE", 0x21),
    ("ABS_MISC", 0x28),
];

/// How many bytes one axis is in a reading: a signed 32-bit number.
pub const AXIS_BYTES: usize = 4;

/// One absolute axis an `evdev` node reads: an entry of its `axes`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Axis {
    /// The axis's code, as `EVIOCGABS` takes it: see [`AXES`].
    pub code: u16,
    /// The least value the device must state the axis can take.
    pub minimum: i32,
    /// The greatest value the device must state the axis can take.
    pub maximum: i32,
}

impl Axis {
    /// The axis's Linux name, for a message.
    ///
    /// # Returns
    ///
    /// Its name, such as `ABS_X`; every code an [`Axis`] is made with is
    /// one [`AXES`] has, so `"ABS_?"` is never seen.
    pub fn name(&self) -> &'static str {
        axis_name(self.code).unwrap_or("ABS_?")
    }
}

/// The code of an axis named by its Linux name.
///
/// # Arguments
///
/// * `name` - The name, such as `ABS_X`, exactly as Linux writes it.
///
/// # Returns
///
/// Its code, or `None` where [`AXES`] has no such name.
pub fn axis_code(name: &str) -> Option<u16> {
    AXES.iter().find(|(n, _)| *n == name).map(|(_, code)| *code)
}

/// The Linux name of an axis's code.
///
/// # Arguments
///
/// * `code` - The axis's code.
///
/// # Returns
///
/// Its name, or `None` where [`AXES`] has no such code.
pub fn axis_name(code: u16) -> Option<&'static str> {
    AXES.iter().find(|(_, c)| *c == code).map(|(name, _)| *name)
}

/// What an evdev device says about its link: nothing, its axes being a
/// record list of the node's own, read with its path.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize,
)]
pub struct EvdevParams;

/// What an evdev device says about its link, which is nothing.
///
/// Here all the same, as an IIO device's is: this is where a term belonging
/// to another type of link is refused.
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
/// A message naming the node for a term of another type, or a rule about
/// where a read ends, which a sample has no need of.
pub(crate) fn group_kind_of(
    name: &str,
    g: LinkTerms,
) -> EndpointConfigResult<GroupKind> {
    reject_foreign_fields(name, "evdev", &g, &[])?;
    // A reading is each axis's value, four bytes an axis, so there is
    // nothing for a rule about where a read ends to say.
    reject_stream(name, "evdev", g.stream.is_some())?;
    Ok(GroupKind::Evdev(EvdevParams))
}

/// An evdev node's `axes`, as a node holds them, read.
///
/// # Arguments
///
/// * `what`   - The node's name, for the messages.
/// * `joined` - The list, its entries joined: see `crate::graph::RECORDS`.
///
/// # Returns
///
/// Each axis, in the order a reading gives them.
///
/// # Errors
///
/// A message naming the node for an axis Linux does not have, one named
/// twice, a bound that is not a whole number that fits 32 bits, or a
/// `minimum` that is not less than its `maximum`; and for an empty list.
pub(crate) fn axes_of(what: &str, joined: &str) -> Result<Vec<Axis>, String> {
    if joined.trim().is_empty() {
        return Err(format!(
            "\"{what}\" is an evdev node that names no axes: list the axes \
             each reading reports under axes"
        ));
    }
    let mut axes: Vec<Axis> = Vec::new();
    for entry in crate::graph::entries(joined) {
        let fields = crate::graph::record_fields(entry);
        let field = |name: &str| {
            fields
                .iter()
                .find(|(f, _)| *f == name)
                .map(|(_, value)| *value)
                .unwrap_or_default()
        };
        let named = field("axis");
        let code = axis_code(named).ok_or_else(|| {
            format!(
                "\"{what}\": axes names {named:?}, which is not an absolute \
                 axis Linux has: name one as Linux does, from ABS_X to \
                 ABS_MISC, such as ABS_X or ABS_THROTTLE"
            )
        })?;
        if axes.iter().any(|axis| axis.code == code) {
            return Err(format!(
                "\"{what}\": axes names {named} twice: name it once"
            ));
        }
        let bound = |which: &str| -> Result<i32, String> {
            let text = field(which);
            signed(text).ok_or_else(|| {
                format!(
                    "\"{what}\": axes gives {named} the {which} {text:?}, \
                     and a {which} is a whole number from -2147483648 to \
                     2147483647, such as -32768"
                )
            })
        };
        let (minimum, maximum) = (bound("minimum")?, bound("maximum")?);
        if minimum >= maximum {
            return Err(format!(
                "\"{what}\": axes gives {named} the minimum {minimum} and \
                 the maximum {maximum}, and the minimum must be less than \
                 the maximum: give the range the device states, such as \
                 minimum: -32768 and maximum: 32767"
            ));
        }
        axes.push(Axis {
            code,
            minimum,
            maximum,
        });
    }
    Ok(axes)
}

/// A signed whole number written in decimal, as a bound is.
///
/// Picky, as every number a file states is: an optional minus sign and the
/// digits, nothing before or after, so `12O` and `+5` are refused rather
/// than read as far as they go.
///
/// # Arguments
///
/// * `text` - The number as written.
///
/// # Returns
///
/// The number, or `None` where it is not one or does not fit 32 bits.
fn signed(text: &str) -> Option<i32> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// The text an evdev node's `axes` are held as, for a test or a writer to
/// give a node: each axis's record, joined as a record list's are.
///
/// # Arguments
///
/// * `axes` - The axes.
///
/// # Returns
///
/// The list as a node holds it.
pub fn axes_text(axes: &[Axis]) -> String {
    axes.iter()
        .map(|axis| {
            format!(
                "axis={} minimum={} maximum={}",
                axis.name(),
                axis.minimum,
                axis.maximum
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The name an event device tcs-sim, or a test, makes through `uinput`
/// begins with: how a dummy device is told from a real one. tcs-helpers'
/// `bin/mkuinput` gives the user every event device whose name begins so,
/// and keeps its own copy, being a shell script.
pub const DUMMY_NAME_PREFIX: &str = "tcs-sim";

/// One simulated event device, as the plan of what tcs-sim makes takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Played<'a> {
    /// The device's name.
    pub device: &'a str,
    /// The component its axes are joined to, or `None` where it is joined
    /// to nothing.
    pub component: Option<&'a str>,
    /// Its axes, in the order its node names them, and the terminal of the
    /// component each is joined to, by name, where it is joined.
    pub axes: Vec<(Axis, Option<&'a str>)>,
}

/// An event device tcs-sim makes through uinput, and the devices whose
/// paths lead to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    /// Its name, beginning [`DUMMY_NAME_PREFIX`]: the component's, or the
    /// device's where it is joined to none.
    pub name: String,
    /// Every axis any of its devices reads, in the order of their codes.
    pub axes: Vec<Axis>,
    /// The devices that read it, in the order they were given.
    pub devices: Vec<String>,
}

/// An axis an event device's plan has: the axis, the terminal it is joined
/// to, if any, and the first device that read it, for a message.
type Seen<'a> = (Axis, Option<&'a str>, &'a str);

/// The most bytes a uinput device's name may have, its nul not counted.
const MOST_NAME_BYTES: usize = 79;

/// Plans the event devices tcs-sim makes: one for each component that
/// devices are joined to, which every device joined to it reads, and one
/// for each device joined to none. Two vehicles reading one joystick read
/// one event device, each its own axes, as the lander's two do. An axis
/// two devices read must be the same axis to both: the same range, and
/// joined to the same terminal; otherwise one event device cannot be both,
/// and the two are refused, naming each.
///
/// # Arguments
///
/// * `played` - Every simulated event device with no `sim_address`, in
///              the order of the configurations.
///
/// # Returns
///
/// The event devices, in the order of their first devices.
///
/// # Errors
///
/// A message naming the two devices that disagree about an axis, and how;
/// or the device whose event device's name is too long for uinput.
pub fn planned(played: &[Played<'_>]) -> Result<Vec<Planned>, String> {
    let mut plans: Vec<(Planned, Vec<Seen<'_>>)> = Vec::new();
    for one in played {
        let name = format!(
            "{DUMMY_NAME_PREFIX} {}",
            one.component.unwrap_or(one.device)
        );
        if name.len() > MOST_NAME_BYTES {
            return Err(format!(
                "{}: tcs-sim's event device for it would be called {name:?}, \
                 longer than the {MOST_NAME_BYTES} bytes uinput allows: give \
                 the {} a shorter name",
                one.device,
                if one.component.is_some() {
                    "component"
                } else {
                    "device"
                }
            ));
        }
        // A device joined to nothing has its own event device, which is
        // never shared.
        let shared = one.component.is_some();
        let at = plans
            .iter()
            .position(|(plan, _)| shared && plan.name == name);
        let at = match at {
            Some(at) => at,
            None => {
                plans.push((
                    Planned {
                        name,
                        axes: Vec::new(),
                        devices: Vec::new(),
                    },
                    Vec::new(),
                ));
                plans.len() - 1
            }
        };
        let (plan, seen) = &mut plans[at];
        plan.devices.push(one.device.to_string());
        for &(axis, terminal) in &one.axes {
            match seen.iter().find(|(a, ..)| a.code == axis.code) {
                Some(&(other, other_terminal, by)) => {
                    if (other.minimum, other.maximum)
                        != (axis.minimum, axis.maximum)
                    {
                        return Err(format!(
                            "{by} and {} both read {} of {}, {by} from {} to \
                             {} and {} from {} to {}: one event device has \
                             one range for an axis, so give both the same",
                            one.device,
                            axis.name(),
                            plan.name,
                            other.minimum,
                            other.maximum,
                            one.device,
                            axis.minimum,
                            axis.maximum
                        ));
                    }
                    if other_terminal != terminal {
                        return Err(format!(
                            "{by} and {} both read {} of {}, {by} joined to \
                             {} and {} to {}: one event device's axis is \
                             one terminal, so join both to the same",
                            one.device,
                            axis.name(),
                            plan.name,
                            other_terminal.unwrap_or("nothing"),
                            one.device,
                            terminal.unwrap_or("nothing")
                        ));
                    }
                }
                None => {
                    seen.push((axis, terminal, one.device));
                    plan.axes.push(axis);
                }
            }
        }
    }
    Ok(plans
        .into_iter()
        .map(|(mut plan, _)| {
            plan.axes.sort_by_key(|a| a.code);
            plan
        })
        .collect())
}

/// What a simulated run asks to change on an evdev node that is a real
/// device.
const TO_SIMULATE: &str =
    "point path at an event device tcs-sim makes through uinput, whose name \
     begins tcs-sim, or give a sim_address for tcs-sim to send its readings \
     to";

/// Judges whether an event device is a dummy device: one made through the
/// kernel's `uinput` by tcs-sim or a test, whose name begins
/// [`DUMMY_NAME_PREFIX`]. See [`crate::simulate`].
///
/// A device made through `uinput` is under `/sys/devices/virtual/input`; one
/// made there by anything else, such as a remote-desktop program, is judged
/// hardware, since it is not tcs-sim's to drive.
///
/// # Arguments
///
/// * `host` - The host, whose `/sys` is read.
/// * `path` - The device's path, from the node's `path`.
///
/// # Returns
///
/// The judgement, with what to change if it is a real device.
pub fn judged(
    host: &crate::simulate::Host,
    path: &str,
) -> crate::simulate::Judged {
    match host.device_of(path) {
        Ok(device) => event_device_judged(host, path, &device),
        Err(found) => found.judged("path", TO_SIMULATE),
    }
}

/// Judges an event device by where the kernel keeps it and what it is
/// called.
///
/// # Arguments
///
/// * `host`   - The host, whose `/sys` is read.
/// * `path`   - The device's path, for the messages.
/// * `device` - The event device's directory under `/sys`, whose parent is
///              the input device, which holds its name.
///
/// # Returns
///
/// A dummy device when it is virtual and its name begins
/// [`DUMMY_NAME_PREFIX`], cannot-tell when it has no name, and hardware
/// otherwise.
fn event_device_judged(
    host: &crate::simulate::Host,
    path: &str,
    device: &std::path::Path,
) -> crate::simulate::Judged {
    use crate::simulate::{read_line, Judged};
    let input = device.parent().unwrap_or(device);
    let Some(name) = read_line(&input.join("name")) else {
        return Judged::cannot_tell(
            format!("{path} has no name in {}", input.display()),
            "path",
            TO_SIMULATE,
        );
    };
    let virtual_input = host.sys.join("devices/virtual/input");
    if device.starts_with(&virtual_input) && name.starts_with(DUMMY_NAME_PREFIX)
    {
        Judged::dummy(
            format!("{path} is {name}, an event device made through uinput"),
            "path",
            TO_SIMULATE,
        )
    } else {
        Judged::hardware(
            format!("{path} is {name}, a real input device"),
            "path",
            TO_SIMULATE,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulate::{Host, Verdict};

    /// An axis from -100 to 100, or another range.
    ///
    /// # Arguments
    ///
    /// * `code`  - Its code.
    /// * `least` - Its minimum; its maximum is 100.
    ///
    /// # Returns
    ///
    /// The axis.
    fn axis(code: u16, least: i32) -> Axis {
        Axis {
            code,
            minimum: least,
            maximum: 100,
        }
    }

    /// Two devices joined to one joystick read one event device, named
    /// for it, with both their axes; one joined to nothing has its own.
    #[test]
    fn devices_on_one_component_share_an_event_device() {
        let plans = planned(&[
            Played {
                device: "stick_y",
                component: Some("joystick_3_4"),
                axes: vec![(axis(1, -100), Some("y"))],
            },
            Played {
                device: "stick_x",
                component: Some("joystick_3_4"),
                axes: vec![(axis(0, -100), Some("x"))],
            },
            Played {
                device: "loose",
                component: None,
                axes: vec![(axis(0, 0), None)],
            },
        ])
        .expect("planned");
        assert_eq!(
            plans,
            vec![
                Planned {
                    name: "tcs-sim joystick_3_4".to_string(),
                    axes: vec![axis(0, -100), axis(1, -100)],
                    devices: vec!["stick_y".to_string(), "stick_x".to_string()],
                },
                Planned {
                    name: "tcs-sim loose".to_string(),
                    axes: vec![axis(0, 0)],
                    devices: vec!["loose".to_string()],
                },
            ]
        );
    }

    /// Two devices that read one axis of one event device agree about it,
    /// or are refused, naming both; the same axis read alike is shared.
    #[test]
    fn devices_that_disagree_about_an_axis_are_refused() {
        let reading = |device, least, terminal| Played {
            device,
            component: Some("joystick_3_4"),
            axes: vec![(axis(0, least), Some(terminal))],
        };
        let why = planned(&[reading("a", -100, "x"), reading("b", 0, "x")])
            .expect_err("two ranges");
        assert!(
            why.contains("a and b both read ABS_X of tcs-sim joystick_3_4")
                && why.contains("from -100 to 100")
                && why.contains("from 0 to 100"),
            "{why}"
        );
        let why = planned(&[reading("a", 0, "x"), reading("b", 0, "y")])
            .expect_err("two terminals");
        assert!(why.contains("a joined to x and b to y"), "{why}");
        let plans = planned(&[reading("a", 0, "x"), reading("b", 0, "x")])
            .expect("the same axis");
        assert_eq!(plans[0].axes, vec![axis(0, 0)]);
    }

    /// A name uinput cannot take is refused, naming the device.
    #[test]
    fn a_name_too_long_for_uinput_is_refused() {
        let long = "c".repeat(80);
        let why = planned(&[Played {
            device: "stick",
            component: Some(&long),
            axes: vec![(axis(0, 0), Some("x"))],
        }])
        .expect_err("too long");
        assert!(why.starts_with("stick: ") && why.contains("79"), "{why}");
    }

    /// The axes are read in order, each with its range.
    #[test]
    fn axes_are_read_in_order_with_their_ranges() {
        let axes = axes_of(
            "stick",
            "axis=ABS_X minimum=-100 maximum=100, \
             axis=ABS_Y minimum=0 maximum=100",
        )
        .expect("the axes read");
        assert_eq!(
            axes,
            vec![
                Axis {
                    code: 0x00,
                    minimum: -100,
                    maximum: 100
                },
                Axis {
                    code: 0x01,
                    minimum: 0,
                    maximum: 100
                },
            ]
        );
        assert_eq!(
            axes_text(&axes),
            "axis=ABS_X minimum=-100 maximum=100, \
             axis=ABS_Y minimum=0 maximum=100"
        );
    }

    /// A name Linux does not have, one named twice, an empty list, a range
    /// the wrong way round and a bound written loosely are each refused.
    #[test]
    fn what_is_not_an_axis_and_its_range_is_refused() {
        let refused = |text: &str, said: &str| {
            let why = axes_of("stick", text).expect_err(text);
            assert!(why.contains(said), "{text}: {why}");
        };
        refused("axis=ABS_Q minimum=0 maximum=1", "not an absolute axis");
        refused("axis=abs_x minimum=0 maximum=1", "not an absolute axis");
        refused("axis=ABS_MT_SLOT minimum=0 maximum=1", "not an absolute");
        refused(
            "axis=ABS_X minimum=0 maximum=1, axis=ABS_X minimum=0 maximum=1",
            "twice",
        );
        refused("", "names no axes");
        refused("axis=ABS_X minimum=5 maximum=5", "must be less");
        refused("axis=ABS_X minimum=6 maximum=5", "must be less");
        refused("axis=ABS_X minimum=12O maximum=500", "whole number");
        refused("axis=ABS_X minimum=+1 maximum=5", "whole number");
        refused("axis=ABS_X minimum=0 maximum=2147483648", "whole number");
        refused("axis=ABS_X maximum=5", "whole number");
    }

    /// The table is in the order of the codes, each named and numbered
    /// once.
    #[test]
    fn the_axes_are_in_order_of_their_codes() {
        for pair in AXES.windows(2) {
            assert!(pair[0].1 < pair[1].1, "{:?} {:?}", pair[0], pair[1]);
        }
        assert_eq!(axis_code("ABS_MISC"), Some(0x28));
        assert_eq!(axis_name(0x06), Some("ABS_THROTTLE"));
    }

    /// An event device made through uinput and named for tcs-sim is a dummy
    /// device; one of a real driver, or a virtual one of another program's,
    /// is hardware.
    #[test]
    fn only_a_virtual_device_named_for_tcs_sim_is_a_dummy() {
        let sys = tempfile::tempdir().unwrap();
        let host = Host {
            sys: sys.path().to_path_buf(),
        };
        let make = |dir: &str, name: &str| {
            let input = sys.path().join(dir);
            tcsos::fs::create_dir_all(input.join("event9")).unwrap();
            tcsos::fs::write(input.join("name"), format!("{name}\n")).unwrap();
            input.join("event9")
        };
        let ours = make("devices/virtual/input/input9", "tcs-sim stick");
        let theirs = make("devices/virtual/input/input8", "xrdp keyboard");
        let real =
            make("devices/pci0000:00/usb1/1-1/input/input7", "tcs-sim stick");
        let verdict = |device: &std::path::Path| {
            event_device_judged(&host, "/dev/input/event9", device).verdict
        };
        assert_eq!(verdict(&ours), Verdict::Dummy);
        assert_eq!(verdict(&theirs), Verdict::Hardware);
        assert_eq!(verdict(&real), Verdict::Hardware);
    }
}
