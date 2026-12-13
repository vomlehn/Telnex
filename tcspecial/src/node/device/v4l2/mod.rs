//! The v4l2 endpoint: a camera, read through Video4Linux2 for its newest
//! frame.
//!
//! Experimental: run against vivid, the kernel's virtual video driver, by
//! `tests/kernel-dummies.rs`, and against tcs-sim at a `sim_address` by
//! `tests/simulated-devices.rs`; see "What Is Supported and What Is
//! Experimental" in `docs/tcspecial-design.rst`.
//!
//! As it opens, the device is asked for the frame its node states -- the
//! width, height and pixel format -- and refused, naming what it gave
//! instead, if it will not give exactly that, or if the frame it gives may
//! be more than a reading may: a conversion after it would otherwise be
//! handed a frame it was not written for. Its buffers are mapped then, and
//! reused for every frame, so that a reading allocates nothing.
//!
//! A reading is a sample: the newest frame the device has finished, every
//! older one given back to it unread. The descriptor is readable when a
//! frame is finished, but the node is read on its schedule, so the endpoint
//! says a reading is always due and a read with no new frame is a read of
//! nothing.
//!
//! Not locked against another tcspecial, as a serial line is (see
//! `crate::exclusive`): V4L2 itself gives a device's stream to the first
//! that starts one, and refuses another with `EBUSY`.
//!
//! Only captured from: nothing is written to it.

use std::fs::File;

use log::info;
use tcsos::linux::v4l2::{
    fourcc, fourcc_text, Device, Stream, CAP_STREAMING, CAP_VIDEO_CAPTURE,
};
use tcsos::wait::{Ready, Source, Waitable};

use tcsprotocol::node::device::v4l2::FRAME_BYTES_MOST;
use tcsprotocol::{TcsError, TcsResult, V4l2Config};

use crate::endpoint::{
    wait_for_fds, EndpointReadable, EndpointWaitable, EndpointWritable,
    WaitResult,
};

/// A camera, streaming.
pub struct V4l2Endpoint {
    /// The node this endpoint belongs to, for its messages.
    what: String,
    /// The stream.
    stream: Stream,
    /// Its path, for the messages.
    path: String,
}

impl V4l2Endpoint {
    /// Opens the device the configuration names, sets its frame, maps its
    /// buffers and starts it streaming, and logs what it is.
    ///
    /// # Arguments
    ///
    /// * `what`   - The node's name, for the endpoint's messages.
    /// * `config` - The device and its frame.
    ///
    /// # Returns
    ///
    /// The endpoint, streaming.
    ///
    /// # Errors
    ///
    /// `TcsError::Endpoint` if the device cannot be opened, is not a video
    /// capture device that streams, will not give the frame asked for, or
    /// gives one that may be too large.
    pub fn new(what: &str, config: &V4l2Config) -> TcsResult<Self> {
        let path = &config.path;
        let failed = |doing: &str, e: std::io::Error| {
            TcsError::Endpoint(format!(
                "{what}: cannot {doing} the video device {path}: {e}"
            ))
        };
        let device = Device::open(path).map_err(|e| {
            TcsError::Endpoint(format!(
                "{what}: cannot open the video device {path}: {e}. A video \
                 device is /dev/videoN, which `v4l2-ctl --list-devices` \
                 lists; one that cannot be opened commonly belongs to \
                 another user, who is in the video group"
            ))
        })?;
        let capability = device.capability().map_err(|e| {
            TcsError::Endpoint(format!(
                "{what}: {path} does not answer as a video device does \
                 ({e}): point path at a /dev/videoN that \
                 `v4l2-ctl --list-devices` lists"
            ))
        })?;
        let wanted = CAP_VIDEO_CAPTURE | CAP_STREAMING;
        if capability.device_caps & wanted != wanted {
            return Err(TcsError::Endpoint(format!(
                "{what}: {path} is {} ({}), which does not capture video \
                 into streamed buffers: a camera often gives a second \
                 device for its metadata, so point path at the other one",
                capability.card, capability.driver
            )));
        }
        let asked = fourcc(config.pixel_format.as_bytes().try_into().map_err(
            |_| {
                TcsError::Endpoint(format!(
                    "{what}: the pixel format \"{}\" is not four characters",
                    config.pixel_format
                ))
            },
        )?);
        let set = device
            .set_format(config.width, config.height, asked)
            .map_err(|e| failed("set the frame of", e))?;
        if (set.width, set.height, set.fourcc)
            != (config.width, config.height, asked)
        {
            return Err(TcsError::Endpoint(format!(
                "{what}: {path} was asked for a {} by {} {} frame and gave \
                 {} by {} {}: give width, height and pixel_format as one of \
                 the frames `v4l2-ctl --list-formats-ext -d {path}` lists",
                config.width,
                config.height,
                config.pixel_format,
                set.width,
                set.height,
                fourcc_text(set.fourcc)
            )));
        }
        if set.sizeimage as usize > FRAME_BYTES_MOST {
            return Err(TcsError::Endpoint(format!(
                "{what}: {path} says a {} by {} {} frame may be {} bytes, and \
                 a v4l2 node's frame may be no more than {FRAME_BYTES_MOST}: \
                 give a smaller width and height",
                config.width, config.height, config.pixel_format, set.sizeimage
            )));
        }
        let stream = device
            .stream(config.buffers)
            .map_err(|e| failed("stream from", e))?;
        info!(
            "{what}: the video device {path}, {} ({}), streams {} by {} {} \
             frames of up to {} bytes into {} buffers",
            capability.card,
            capability.driver,
            set.width,
            set.height,
            config.pixel_format,
            set.sizeimage,
            stream.buffers()
        );
        Ok(Self {
            what: what.to_string(),
            stream,
            path: path.clone(),
        })
    }

    /// Makes the writer this endpoint is paired with, which has nothing to
    /// write: a stream's buffers are mapped once, so it shares the
    /// descriptor and nothing else.
    ///
    /// # Returns
    ///
    /// The writer.
    ///
    /// # Errors
    ///
    /// `TcsError::Io` if the descriptor cannot be duplicated.
    pub fn writer(&self) -> TcsResult<V4l2Writer> {
        Ok(V4l2Writer {
            what: self.what.clone(),
            device: self.stream.try_clone_device()?,
            path: self.path.clone(),
        })
    }
}

impl EndpointWaitable for V4l2Endpoint {
    fn io_source(&self) -> Source {
        self.stream.source()
    }

    /// Waits for a finished frame, or a command.
    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointReadable for V4l2Endpoint {
    /// The newest frame the device has finished, as it gave it; nothing
    /// where it has finished none since the last.
    fn read(&mut self, buffer: &mut [u8]) -> TcsResult<usize> {
        match self.stream.newest(buffer) {
            Ok(frame) => Ok(frame.unwrap_or(0)),
            Err(e) => Err(TcsError::Endpoint(format!(
                "{}: cannot take a frame from the video device {}: {e}",
                self.what, self.path
            ))),
        }
    }

    /// Always: the node is read on its schedule, and a read with no new
    /// frame is a read of nothing.
    fn due(&self) -> bool {
        true
    }
}

/// The writer a camera's endpoint is paired with, which refuses what is
/// written to it.
pub struct V4l2Writer {
    /// The node this endpoint belongs to, for its messages.
    what: String,
    /// The device, a second descriptor, for what is waited on.
    device: File,
    /// Its path, for the messages.
    path: String,
}

impl EndpointWaitable for V4l2Writer {
    fn io_source(&self) -> Source {
        self.device.source()
    }

    /// Waits as the reader does.
    fn wait_for_event(
        &self,
        cmd: Source,
        timeout_ms: i32,
    ) -> TcsResult<WaitResult> {
        wait_for_fds(self.io_source(), cmd, Ready::READ, timeout_ms)
    }
}

impl EndpointWritable for V4l2Writer {
    /// Nothing is written to a camera.
    ///
    /// A link into a v4l2 node is refused where the configuration is
    /// checked, so nothing reaches this in a run that got as far as
    /// starting; reported all the same rather than quietly dropped.
    fn write(&mut self, _data: &[u8]) -> TcsResult<usize> {
        Err(TcsError::Endpoint(format!(
            "{}: {} is a video device, which is only captured from",
            self.what, self.path
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frame every test asks for, of a device at a path.
    ///
    /// # Arguments
    ///
    /// * `path` - The device.
    ///
    /// # Returns
    ///
    /// A 160 by 120 grey frame of it, in two buffers.
    fn config(path: &str) -> V4l2Config {
        V4l2Config {
            path: path.to_string(),
            width: 160,
            height: 120,
            pixel_format: "GREY".to_string(),
            buffers: 2,
        }
    }

    /// A device that is not there is reported, and the message says how
    /// to find the right one.
    #[test]
    fn a_device_that_is_not_there_is_reported() {
        let said = match V4l2Endpoint::new("camera", &config("/dev/nonesuch")) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("this host has a device called nonesuch"),
        };
        assert!(
            said.contains("/dev/nonesuch")
                && said.contains("v4l2-ctl --list-devices"),
            "{said}"
        );
    }

    /// What is not a video device is refused as it is opened, before a
    /// frame could be asked of it.
    #[test]
    fn what_is_not_a_video_device_is_refused() {
        let said = match V4l2Endpoint::new("camera", &config("/dev/null")) {
            Err(e) => format!("{e}"),
            Ok(_) => panic!("/dev/null streamed"),
        };
        assert!(said.contains("does not answer as a video device"), "{said}");
    }
}
