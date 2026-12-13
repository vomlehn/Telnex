//! A v4l2 device: a camera, read through Video4Linux2 for its newest frame.
//!
//! Linux gives each video capture device as `/dev/videoN`, read through
//! V4L2, the kernel's video interface. A `v4l2` node reads one: it asks
//! for the frame size and pixel format its node states, refuses a device
//! that will not give exactly that, and streams frames into buffers mapped
//! as it opens. See "V4l2 Devices: a Camera" in
//! `docs/tcspecial-design.rst`.
//!
//! Called `v4l2`, as the kernel calls the interface, and not `camera`: it
//! reads any video capture device -- a frame grabber or a thermal imager
//! as well as a camera -- and reads it through that interface alone.
//!
//! A reading is one whole frame, as the device gave it, at most
//! [`FRAME_BYTES_MOST`] bytes: small, because a frame is sent on as one
//! datum, and a link to the ground carries little. It is a sample: on the
//! node's `polling_interval`, or its group's, the newest frame the device
//! has finished is taken, and every older one given back to it unread, so
//! that a reading is the scene as last seen and never a queue that falls
//! behind. So it states no `read_size`, the frame saying its own size.
//!
//! Only read: capture only, and nothing the ground sends reaches it.

use serde::{Deserialize, Serialize};

use crate::endpoint_config::{
    reject_foreign_fields, reject_stream, EndpointConfigResult, GroupKind,
    LinkTerms,
};

/// The most bytes a frame may be: 32 KiB, as the user chose. A frame is
/// sent on as one datum, which may be no more than a UDP datagram, and
/// most links to the ground carry far less; one this small is a thumbnail
/// or a small grey image, or a compressed frame of one.
pub const FRAME_BYTES_MOST: usize = 32 * 1024;

/// How many buffers a device streams into where its node does not say:
/// two, one filling while the other holds the newest frame.
pub const BUFFERS_DEFAULT: u32 = 2;

/// The fewest buffers a stream may have: see [`BUFFERS_DEFAULT`].
pub const BUFFERS_LEAST: u32 = 2;

/// The most buffers a stream may have: V4L2's own most, `VIDEO_MAX_FRAME`.
pub const BUFFERS_MOST: u32 = 32;

/// The attributes only a v4l2 node has, besides its `path`, in the order
/// its section of the design gives them.
pub const ATTRIBUTES: [&str; 4] =
    ["width", "height", "pixel_format", "buffers"];

/// The pixel formats whose frames are a fixed size, with how many bytes
/// each pixel takes, in alphabetical order: a frame of one of these that
/// would be more than [`FRAME_BYTES_MOST`] is refused as the configuration
/// is loaded. Others -- a compressed format such as `MJPG`, whose frames
/// vary -- are held to it by the size the device gives as it opens.
const FIXED_FORMATS: [(&str, usize); 7] = [
    ("BGR3", 3),
    ("GREY", 1),
    ("RGB3", 3),
    ("RGBP", 2),
    ("UYVY", 2),
    ("Y16 ", 2),
    ("YUYV", 2),
];

/// A v4l2 device's link terms, of which it has none: what it is is its
/// `path`, and its frame's terms are its own attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct V4l2Params;

/// What a v4l2 device says about its link, which is nothing.
///
/// Here all the same: this is where a term belonging to another type of
/// link is refused.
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
/// where a read ends, which a whole frame has no need of.
pub(crate) fn group_kind_of(
    name: &str,
    g: LinkTerms,
) -> EndpointConfigResult<GroupKind> {
    reject_foreign_fields(name, "v4l2", &g, &[])?;
    reject_stream(name, "v4l2", g.stream.is_some())?;
    Ok(GroupKind::V4l2(V4l2Params))
}

/// A frame's terms, as a node states them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Frame {
    /// Width, in pixels.
    pub(crate) width: u32,
    /// Height, in pixels.
    pub(crate) height: u32,
    /// The pixel format: V4L2's four-character code.
    pub(crate) pixel_format: String,
    /// How many buffers to stream into.
    pub(crate) buffers: u32,
}

/// Reads a v4l2 node's frame terms, and refuses a frame of a fixed-size
/// format that would be more than [`FRAME_BYTES_MOST`].
///
/// # Arguments
///
/// * `what`  - The node's name, for the messages.
/// * `get`   - Gives an attribute's value, if the node states it.
///
/// # Returns
///
/// The terms.
///
/// # Errors
///
/// A message naming the node and the attribute for one missing, one not a
/// whole number in its range, a pixel format not four characters, or a
/// frame too large.
pub(crate) fn frame_of<'a>(
    what: &str,
    get: impl Fn(&str) -> Option<&'a str>,
) -> Result<Frame, String> {
    let size = |attribute: &str| -> Result<u32, String> {
        let Some(said) = get(attribute) else {
            return Err(format!(
                "\"{what}\" is a v4l2 node that gives no {attribute}: give \
                 the frame's {attribute} in pixels, as the camera's \
                 `v4l2-ctl --list-formats-ext` lists its sizes"
            ));
        };
        match crate::whole::whole_u32(said) {
            Ok(0) | Err(_) => Err(format!(
                "\"{what}\": {attribute} is \"{said}\", which is not a whole \
                 number of pixels more than nought"
            )),
            Ok(pixels) => Ok(pixels),
        }
    };
    let width = size("width")?;
    let height = size("height")?;
    let Some(pixel_format) = get("pixel_format") else {
        return Err(format!(
            "\"{what}\" is a v4l2 node that gives no pixel_format: give \
             V4L2's four-character code for it, such as GREY or MJPG, as \
             `v4l2-ctl --list-formats` lists them"
        ));
    };
    if pixel_format.len() != 4
        || !pixel_format
            .bytes()
            .all(|b| b.is_ascii_graphic() || b == b' ')
    {
        return Err(format!(
            "\"{what}\": pixel_format is \"{pixel_format}\", which is not a \
             four-character code: give exactly four characters, such as \
             GREY or MJPG, a short one padded with spaces as V4L2 pads it \
             (\"Y16 \")"
        ));
    }
    let buffers = match get("buffers") {
        None => BUFFERS_DEFAULT,
        Some(said) => match crate::whole::whole_u32(said) {
            Ok(n) if (BUFFERS_LEAST..=BUFFERS_MOST).contains(&n) => n,
            _ => {
                return Err(format!(
                    "\"{what}\": buffers is \"{said}\", which is not a whole \
                     number from {BUFFERS_LEAST} to {BUFFERS_MOST}: one buffer \
                     fills while another holds the newest frame, and V4L2 \
                     gives no more than {BUFFERS_MOST}"
                ))
            }
        },
    };
    if let Some(bytes) = fixed_frame_bytes(width, height, pixel_format) {
        if bytes > FRAME_BYTES_MOST as u64 {
            return Err(format!(
                "\"{what}\": a {width} by {height} {pixel_format} frame is \
                 {bytes} bytes, and a v4l2 node's frame may be no more than \
                 {FRAME_BYTES_MOST}: give a smaller width and height, or a \
                 format with fewer bytes to a pixel, such as GREY"
            ));
        }
    }
    Ok(Frame {
        width,
        height,
        pixel_format: pixel_format.to_string(),
        buffers,
    })
}

/// How many bytes a frame of a fixed-size format is, without padding.
///
/// # Arguments
///
/// * `width`        - Width, in pixels.
/// * `height`       - Height, in pixels.
/// * `pixel_format` - The four-character code.
///
/// # Returns
///
/// The bytes, or `None` for a format whose frames vary or that is not
/// listed in [`FIXED_FORMATS`].
fn fixed_frame_bytes(
    width: u32,
    height: u32,
    pixel_format: &str,
) -> Option<u64> {
    FIXED_FORMATS
        .iter()
        .find(|(code, _)| *code == pixel_format)
        .map(|(_, per)| u64::from(width) * u64::from(height) * *per as u64)
}

/// The name of the kernel's virtual video driver, vivid, whose capture
/// devices are the dummy ones: their names begin with it and a hyphen,
/// such as `vivid-000-vid-cap`. From
/// `drivers/media/test-drivers/vivid/vivid-core.c`.
pub const DUMMY_DRIVER: &str = "vivid";

/// What a simulated run asks to change on a v4l2 node that is a real
/// device.
const TO_SIMULATE: &str =
    "point path at a capture device of vivid, the kernel's virtual video \
     driver, or give a sim_address for tcs-sim to send its frames to";

/// Judges whether a video device is a dummy device: one of vivid's, under
/// its platform device and named for it. See [`crate::simulate`].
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
        Ok(device) => video_judged(host, path, &device),
        Err(found) => found.judged("path", TO_SIMULATE),
    }
}

/// Judges a video device by where the kernel keeps it and what it is
/// called.
///
/// # Arguments
///
/// * `host`   - The host, whose `/sys` is read.
/// * `path`   - The device's path, for the messages.
/// * `device` - The device's directory under `/sys`, which holds its name.
///
/// # Returns
///
/// A dummy device when it is under vivid's platform device and named for
/// it, cannot-tell when it has no name, and hardware otherwise.
fn video_judged(
    host: &crate::simulate::Host,
    path: &str,
    device: &std::path::Path,
) -> crate::simulate::Judged {
    use crate::simulate::{read_line, Judged};
    let Some(name) = read_line(&device.join("name")) else {
        return Judged::cannot_tell(
            format!(
                "{path} has no name in {}: it is not a video device",
                device.display()
            ),
            "path",
            TO_SIMULATE,
        );
    };
    let platform = host.sys.join("devices/platform");
    let under_vivid = device.strip_prefix(&platform).is_ok_and(|rest| {
        rest.components().next().is_some_and(|first| {
            let first = first.as_os_str().to_string_lossy();
            first == DUMMY_DRIVER
                || first.starts_with(&format!("{DUMMY_DRIVER}."))
        })
    });
    if under_vivid && name.starts_with(&format!("{DUMMY_DRIVER}-")) {
        Judged::dummy(
            format!("{path} is {name}, a device of vivid, the kernel's"),
            "path",
            TO_SIMULATE,
        )
    } else {
        Judged::hardware(
            format!("{path} is {name}, a real video device"),
            "path",
            TO_SIMULATE,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulate::{Host, Verdict};

    /// The attributes a node gives, looked up as `frame_of` asks.
    fn said<'a>(
        given: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&str) -> Option<&'a str> {
        move |name| given.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
    }

    /// A frame's terms are read, buffers defaulting to two.
    #[test]
    fn a_frame_is_read_from_its_attributes() {
        let frame = frame_of(
            "camera",
            said(&[
                ("width", "160"),
                ("height", "120"),
                ("pixel_format", "GREY"),
            ]),
        )
        .expect("a frame");
        assert_eq!(
            frame,
            Frame {
                width: 160,
                height: 120,
                pixel_format: "GREY".to_string(),
                buffers: BUFFERS_DEFAULT,
            }
        );
    }

    /// A fixed-size frame over 32 KiB is refused as the configuration is
    /// loaded; one exactly 32 KiB is not, nor a compressed one, whose size
    /// the device gives.
    #[test]
    fn a_frame_too_large_is_refused_when_its_size_is_known() {
        let frame = |w: &'static str, h: &'static str, f: &'static str| {
            frame_of(
                "camera",
                said(&[("width", w), ("height", h), ("pixel_format", f)]),
            )
        };
        let why = frame("640", "480", "YUYV").expect_err("600 KiB");
        assert!(
            why.contains("614400 bytes") && why.contains("32768"),
            "{why}"
        );
        assert!(frame("128", "128", "YUYV").is_ok(), "exactly 32 KiB");
        assert!(frame("129", "128", "YUYV").is_err(), "a line more");
        assert!(frame("640", "480", "MJPG").is_ok(), "compressed");
    }

    /// Each term is held to its form: sizes more than nought, a code of
    /// exactly four characters, buffers in V4L2's range; and each is
    /// required but buffers.
    #[test]
    fn each_term_is_held_to_its_form() {
        let with = |extra: (&'static str, &'static str)| {
            // Small enough for any of the formats tried below.
            let mut given = vec![
                ("width", "80"),
                ("height", "60"),
                ("pixel_format", "GREY"),
            ];
            given.retain(|(n, _)| *n != extra.0);
            if !extra.1.is_empty() {
                given.push(extra);
            }
            frame_of("camera", |name| {
                given.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
            })
        };
        for bad in [
            ("width", "0"),
            ("width", "160O"),
            ("height", "-1"),
            ("pixel_format", "GRY"),
            ("pixel_format", "GREYS"),
            ("buffers", "1"),
            ("buffers", "33"),
        ] {
            assert!(with(bad).is_err(), "{bad:?}");
        }
        for missing in ["width", "height", "pixel_format"] {
            let why = with((missing, "")).expect_err(missing);
            assert!(why.contains(&format!("no {missing}")), "{why}");
        }
        assert_eq!(with(("buffers", "4")).map(|f| f.buffers), Ok(4));
        assert!(with(("pixel_format", "Y16 ")).is_ok());
    }

    /// Only a device under vivid's platform device and named for it is a
    /// dummy; a USB camera is a real one, and a device with no name says
    /// nothing.
    #[test]
    fn only_a_vivid_device_is_a_dummy() {
        let sys = tempfile::tempdir().unwrap();
        let host = Host {
            sys: sys.path().to_path_buf(),
        };
        let make = |dir: &str, name: Option<&str>| {
            let video = sys.path().join(dir);
            tcsos::fs::create_dir_all(&video).unwrap();
            if let Some(name) = name {
                tcsos::fs::write(video.join("name"), format!("{name}\n"))
                    .unwrap();
            }
            video
        };
        let vivid = make(
            "devices/platform/vivid.0/video4linux/video0",
            Some("vivid-000-vid-cap"),
        );
        let usb = make(
            "devices/pci0000:00/0000:00:14.0/usb1/1-1/1-1:1.0/video4linux/\
             video1",
            Some("HD Webcam"),
        );
        // Named as vivid names its devices, but not one of its.
        let posing = make(
            "devices/virtual/video4linux/video2",
            Some("vivid-000-vid-cap"),
        );
        let none = make("devices/platform/vivid.0/video4linux/video3", None);
        let verdict = |device: &std::path::Path| {
            video_judged(&host, "/dev/video0", device).verdict
        };
        assert_eq!(verdict(&vivid), Verdict::Dummy);
        assert_eq!(verdict(&usb), Verdict::Hardware);
        assert_eq!(verdict(&posing), Verdict::Hardware);
        assert_eq!(verdict(&none), Verdict::CannotTell);
    }
}
