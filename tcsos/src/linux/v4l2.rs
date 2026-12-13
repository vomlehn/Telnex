//! Video capture devices through Video4Linux2 (V4L2), `/dev/videoN`.
//!
//! What a node does with a device -- which size and pixel format it
//! insists on, how large a frame may be -- is the node's. This is the
//! kernel's part alone: asking what a device is, setting its format and
//! saying what the driver set, and streaming frames into buffers mapped
//! from the device, which are mapped once, as the stream starts, and
//! reused, so that taking a frame allocates nothing. Linux alone.
//!
//! A stream is sampled: [`Stream::newest`] takes the newest frame the
//! device has finished and gives every older one back to it, so a
//! reading is the scene as it was last seen, never a queue that falls
//! behind.

use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;

use crate::linux::ioctl::{ioc, IOC_READ, IOC_WRITE};

/// `V4L2_BUF_TYPE_VIDEO_CAPTURE`: a single-planar capture stream.
const BUF_TYPE_VIDEO_CAPTURE: u32 = 1;
/// `V4L2_MEMORY_MMAP`: buffers the driver owns, mapped into the reader.
const MEMORY_MMAP: u32 = 1;
/// `V4L2_FIELD_NONE`: whole frames, not interlaced fields.
const FIELD_NONE: u32 = 1;
/// `V4L2_CAP_VIDEO_CAPTURE`: the device captures single-planar video.
pub const CAP_VIDEO_CAPTURE: u32 = 0x0000_0001;
/// `V4L2_CAP_STREAMING`: the device streams through mapped buffers.
pub const CAP_STREAMING: u32 = 0x0400_0000;
/// `V4L2_BUF_FLAG_ERROR`: the frame in the buffer is damaged.
const BUF_FLAG_ERROR: u32 = 0x0000_0040;

/// `struct v4l2_capability`: what a device is and can do.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct RawCapability {
    /// The driver's name, nul-padded.
    driver: [u8; 16],
    /// The device's name, nul-padded.
    card: [u8; 32],
    /// Where it is attached, nul-padded.
    bus_info: [u8; 32],
    /// The driver's version.
    version: u32,
    /// What the whole physical device can do.
    capabilities: u32,
    /// What this device node can do.
    device_caps: u32,
    /// Reserved.
    reserved: [u32; 3],
}

/// `struct v4l2_pix_format`: a single-planar frame's size and layout.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct RawPixFormat {
    /// Width, in pixels.
    width: u32,
    /// Height, in pixels.
    height: u32,
    /// The pixel format's four-character code.
    pixelformat: u32,
    /// How the frame is divided into fields.
    field: u32,
    /// Bytes in each line, padding included.
    bytesperline: u32,
    /// Bytes in the whole frame: the most a frame may be, for a format
    /// that is compressed.
    sizeimage: u32,
    /// The colour space.
    colorspace: u32,
    /// Private to the format.
    priv_: u32,
    /// The format's flags.
    flags: u32,
    /// The Y'CbCr or HSV encoding.
    enc: u32,
    /// The quantization range.
    quantization: u32,
    /// The transfer function.
    xfer_func: u32,
}

/// The union of `struct v4l2_format`, which is 200 bytes and as aligned as
/// a pointer, one of its members holding pointers.
#[repr(C)]
#[derive(Clone, Copy)]
union RawFormatUnion {
    /// The single-planar frame.
    pix: RawPixFormat,
    /// The union's whole size.
    raw: [u8; 200],
    /// Gives the union a pointer's alignment, as the kernel's has.
    _align: [usize; 0],
}

/// `struct v4l2_format`.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawFormat {
    /// The stream's type.
    type_: u32,
    /// The format.
    fmt: RawFormatUnion,
}

/// `struct v4l2_requestbuffers`.
#[repr(C)]
#[derive(Debug, Default)]
struct RawRequestBuffers {
    /// How many buffers are asked for; how many were given.
    count: u32,
    /// The stream's type.
    type_: u32,
    /// How the buffers' memory is had.
    memory: u32,
    /// What the queue can do.
    capabilities: u32,
    /// Flags.
    flags: u8,
    /// Reserved.
    reserved: [u8; 3],
}

/// `struct v4l2_timecode`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct RawTimecode {
    /// Its kind.
    type_: u32,
    /// Its flags.
    flags: u32,
    /// Frames.
    frames: u8,
    /// Seconds.
    seconds: u8,
    /// Minutes.
    minutes: u8,
    /// Hours.
    hours: u8,
    /// User bits.
    userbits: [u8; 4],
}

/// The memory union of `struct v4l2_buffer`, as large as a pointer.
#[repr(C)]
#[derive(Clone, Copy)]
union RawBufferMemory {
    /// Where a mapped buffer is, as an offset to map it at.
    offset: u32,
    /// The union's whole size: a user pointer's.
    userptr: libc::c_ulong,
}

/// `struct v4l2_buffer`.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawBuffer {
    /// Which buffer.
    index: u32,
    /// The stream's type.
    type_: u32,
    /// How many bytes of it the frame fills.
    bytesused: u32,
    /// Its flags.
    flags: u32,
    /// How the frame is divided into fields.
    field: u32,
    /// When it was captured.
    timestamp: libc::timeval,
    /// Its timecode.
    timecode: RawTimecode,
    /// Its place in the stream.
    sequence: u32,
    /// How its memory is had.
    memory: u32,
    /// Where its memory is.
    m: RawBufferMemory,
    /// Its size.
    length: u32,
    /// Reserved.
    reserved2: u32,
    /// A request's descriptor, or reserved.
    request_fd: i32,
}

impl RawBuffer {
    /// A buffer of a capture stream's mapped memory, its other fields
    /// nought.
    ///
    /// # Arguments
    ///
    /// * `index` - Which buffer.
    ///
    /// # Returns
    ///
    /// It.
    fn of(index: u32) -> RawBuffer {
        RawBuffer {
            index,
            type_: BUF_TYPE_VIDEO_CAPTURE,
            bytesused: 0,
            flags: 0,
            field: 0,
            timestamp: libc::timeval {
                tv_sec: 0,
                tv_usec: 0,
            },
            timecode: RawTimecode::default(),
            sequence: 0,
            memory: MEMORY_MMAP,
            m: RawBufferMemory { userptr: 0 },
            length: 0,
            reserved2: 0,
            request_fd: 0,
        }
    }
}

// The kernel's layouts on a 64-bit machine, whose sizes the request
// numbers carry.
#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<RawCapability>() == 104);
    assert!(std::mem::size_of::<RawFormat>() == 208);
    assert!(std::mem::size_of::<RawRequestBuffers>() == 20);
    assert!(std::mem::size_of::<RawBuffer>() == 88);
};

/// `VIDIOC_QUERYCAP`.
const VIDIOC_QUERYCAP: libc::c_ulong =
    ioc(IOC_READ, b'V', 0, std::mem::size_of::<RawCapability>());
/// `VIDIOC_S_FMT`.
const VIDIOC_S_FMT: libc::c_ulong = ioc(
    IOC_READ | IOC_WRITE,
    b'V',
    5,
    std::mem::size_of::<RawFormat>(),
);
/// `VIDIOC_REQBUFS`.
const VIDIOC_REQBUFS: libc::c_ulong = ioc(
    IOC_READ | IOC_WRITE,
    b'V',
    8,
    std::mem::size_of::<RawRequestBuffers>(),
);
/// `VIDIOC_QUERYBUF`.
const VIDIOC_QUERYBUF: libc::c_ulong = ioc(
    IOC_READ | IOC_WRITE,
    b'V',
    9,
    std::mem::size_of::<RawBuffer>(),
);
/// `VIDIOC_QBUF`.
const VIDIOC_QBUF: libc::c_ulong = ioc(
    IOC_READ | IOC_WRITE,
    b'V',
    15,
    std::mem::size_of::<RawBuffer>(),
);
/// `VIDIOC_DQBUF`.
const VIDIOC_DQBUF: libc::c_ulong = ioc(
    IOC_READ | IOC_WRITE,
    b'V',
    17,
    std::mem::size_of::<RawBuffer>(),
);
/// `VIDIOC_STREAMON`.
const VIDIOC_STREAMON: libc::c_ulong =
    ioc(IOC_WRITE, b'V', 18, std::mem::size_of::<libc::c_int>());
/// `VIDIOC_STREAMOFF`.
const VIDIOC_STREAMOFF: libc::c_ulong =
    ioc(IOC_WRITE, b'V', 19, std::mem::size_of::<libc::c_int>());

/// What a device says it is and can do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability {
    /// The driver's name, such as `vivid` or `uvcvideo`.
    pub driver: String,
    /// The device's name.
    pub card: String,
    /// What this device node can do: `CAP_*` bits.
    pub device_caps: u32,
}

/// A frame's size and layout, as the driver set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    /// Width, in pixels.
    pub width: u32,
    /// Height, in pixels.
    pub height: u32,
    /// The pixel format's four-character code.
    pub fourcc: u32,
    /// Bytes in the whole frame: the most one may be.
    pub sizeimage: u32,
}

/// A four-character code as V4L2 holds it: the first character in the
/// least significant byte.
///
/// # Arguments
///
/// * `code` - The four characters, such as `b"GREY"`.
///
/// # Returns
///
/// The code.
pub const fn fourcc(code: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*code)
}

/// A four-character code as text, for a message.
///
/// # Arguments
///
/// * `code` - The code.
///
/// # Returns
///
/// Its four characters, any that is not printable ASCII as `?`.
pub fn fourcc_text(code: u32) -> String {
    code.to_le_bytes()
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '?'
            }
        })
        .collect()
}

/// A V4L2 device, open for capture.
#[derive(Debug)]
pub struct Device {
    /// The device.
    file: File,
}

impl Device {
    /// Opens a device, without waiting for a frame.
    ///
    /// # Arguments
    ///
    /// * `path` - Its device: `/dev/videoN`, or a link to one.
    ///
    /// # Returns
    ///
    /// The device.
    ///
    /// # Errors
    ///
    /// What the system said.
    pub fn open(path: &str) -> std::io::Result<Device> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)?;
        Ok(Device { file })
    }

    /// What the device is and can do.
    ///
    /// # Returns
    ///
    /// Its driver, name and capabilities.
    ///
    /// # Errors
    ///
    /// What the system said: `ENOTTY` for a file that is not a V4L2
    /// device.
    pub fn capability(&self) -> std::io::Result<Capability> {
        let mut raw = RawCapability {
            driver: [0; 16],
            card: [0; 32],
            bus_info: [0; 32],
            version: 0,
            capabilities: 0,
            device_caps: 0,
            reserved: [0; 3],
        };
        ask(&self.file, VIDIOC_QUERYCAP, &mut raw)?;
        Ok(Capability {
            driver: text(&raw.driver),
            card: text(&raw.card),
            device_caps: raw.device_caps,
        })
    }

    /// Asks for a capture format, whole frames.
    ///
    /// # Arguments
    ///
    /// * `width`  - Width, in pixels.
    /// * `height` - Height, in pixels.
    /// * `fourcc` - The pixel format's four-character code.
    ///
    /// # Returns
    ///
    /// The format the driver set, which may differ from the one asked
    /// for: a driver takes the nearest it can.
    ///
    /// # Errors
    ///
    /// What the system said.
    pub fn set_format(
        &self,
        width: u32,
        height: u32,
        fourcc: u32,
    ) -> std::io::Result<Format> {
        let mut raw = RawFormat {
            type_: BUF_TYPE_VIDEO_CAPTURE,
            fmt: RawFormatUnion { raw: [0; 200] },
        };
        raw.fmt.pix = RawPixFormat {
            width,
            height,
            pixelformat: fourcc,
            field: FIELD_NONE,
            ..RawPixFormat::default()
        };
        ask(&self.file, VIDIOC_S_FMT, &mut raw)?;
        // SAFETY: a capture stream's format is the union's `pix`, which the
        // driver has written.
        let pix = unsafe { raw.fmt.pix };
        Ok(Format {
            width: pix.width,
            height: pix.height,
            fourcc: pix.pixelformat,
            sizeimage: pix.sizeimage,
        })
    }

    /// Maps buffers from the device and starts it streaming into them.
    ///
    /// # Arguments
    ///
    /// * `count` - How many buffers to ask for: at least two, so that one
    ///             is filled while another holds the newest frame.
    ///
    /// # Returns
    ///
    /// The stream, which stops when dropped.
    ///
    /// # Errors
    ///
    /// What the system said; `EINVAL` where the driver gives fewer than
    /// two buffers.
    pub fn stream(self, count: u32) -> std::io::Result<Stream> {
        let mut asked = RawRequestBuffers {
            count,
            type_: BUF_TYPE_VIDEO_CAPTURE,
            memory: MEMORY_MMAP,
            ..RawRequestBuffers::default()
        };
        ask(&self.file, VIDIOC_REQBUFS, &mut asked)?;
        if asked.count < 2 {
            return Err(std::io::Error::from_raw_os_error(libc::EINVAL));
        }
        let mut stream = Stream {
            file: self.file,
            mapped: Vec::with_capacity(asked.count as usize),
            streaming: false,
        };
        for index in 0..asked.count {
            let mut buffer = RawBuffer::of(index);
            ask(&stream.file, VIDIOC_QUERYBUF, &mut buffer)?;
            // SAFETY: a mapped buffer's memory union holds its offset.
            let offset = unsafe { buffer.m.offset };
            stream.mapped.push(Mapped::of(
                &stream.file,
                offset,
                buffer.length as usize,
            )?);
        }
        for index in 0..asked.count {
            ask(&stream.file, VIDIOC_QBUF, &mut RawBuffer::of(index))?;
        }
        let mut kind = BUF_TYPE_VIDEO_CAPTURE as libc::c_int;
        ask(&stream.file, VIDIOC_STREAMON, &mut kind)?;
        stream.streaming = true;
        Ok(stream)
    }
}

/// One buffer mapped from a device.
///
/// Holds a raw pointer, which would make it neither `Send` nor `Sync`: it
/// is both, by the impls below, because the mapping is this value's alone,
/// made when it is and unmapped when it is dropped, and is read only
/// through `&self`, as a slice of bytes is.
#[derive(Debug)]
struct Mapped {
    /// Where it is mapped.
    at: *mut u8,
    /// Its size.
    length: usize,
}

// SAFETY: see `Mapped`: the mapping is owned and only read.
unsafe impl Send for Mapped {}
// SAFETY: see `Mapped`.
unsafe impl Sync for Mapped {}

impl Mapped {
    /// Maps a buffer, to read.
    ///
    /// # Arguments
    ///
    /// * `file`   - The device.
    /// * `offset` - The buffer's offset, as the driver gave it.
    /// * `length` - Its size.
    ///
    /// # Returns
    ///
    /// The mapping.
    ///
    /// # Errors
    ///
    /// What the system said.
    fn of(file: &File, offset: u32, length: usize) -> std::io::Result<Mapped> {
        // SAFETY: a new shared mapping of the device's buffer, at the
        // offset and of the size the driver gave, which nothing else
        // aliases in this process.
        let at = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                libc::off_t::from(offset),
            )
        };
        if at == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Mapped {
            at: at.cast(),
            length,
        })
    }

    /// The buffer's first bytes.
    ///
    /// # Arguments
    ///
    /// * `used` - How many: at most its size.
    ///
    /// # Returns
    ///
    /// Them.
    fn bytes(&self, used: usize) -> &[u8] {
        // SAFETY: the mapping is `length` bytes, readable, and lives as
        // long as `self`; `used` is held to it.
        unsafe { std::slice::from_raw_parts(self.at, used.min(self.length)) }
    }
}

impl Drop for Mapped {
    /// Unmaps the buffer.
    fn drop(&mut self) {
        // SAFETY: the mapping this value made, unmapped once.
        unsafe {
            libc::munmap(self.at.cast(), self.length);
        }
    }
}

/// A device streaming frames into mapped buffers.
#[derive(Debug)]
pub struct Stream {
    /// The device, closed only after `Drop` has stopped the stream and
    /// unmapped the buffers.
    file: File,
    /// The buffers, by index.
    mapped: Vec<Mapped>,
    /// Whether the stream was started, and so is to be stopped.
    streaming: bool,
}

impl Stream {
    /// Takes the newest frame the device has finished, and gives it and
    /// every older one back to it.
    ///
    /// # Arguments
    ///
    /// * `into` - Where the frame is copied.
    ///
    /// # Returns
    ///
    /// How many bytes the frame is, or `None` where no frame has been
    /// finished since the last was taken.
    ///
    /// # Errors
    ///
    /// What the system said; `EMSGSIZE` for a frame larger than `into`,
    /// and `EIO` for a frame the driver marked damaged, each given back.
    pub fn newest(
        &mut self,
        into: &mut [u8],
    ) -> std::io::Result<Option<usize>> {
        let mut newest: Option<RawBuffer> = None;
        loop {
            let mut taken = RawBuffer::of(0);
            match ask(&self.file, VIDIOC_DQBUF, &mut taken) {
                Ok(()) => {
                    // An older frame than this one goes back at once.
                    if let Some(older) = newest.replace(taken) {
                        self.give_back(older.index)?;
                    }
                }
                Err(e) if e.raw_os_error() == Some(libc::EAGAIN) => break,
                Err(e) => return Err(e),
            }
        }
        let Some(frame) = newest else {
            return Ok(None);
        };
        let copied = self.copy(&frame, into);
        self.give_back(frame.index)?;
        copied.map(Some)
    }

    /// Copies a frame out of its buffer.
    ///
    /// # Arguments
    ///
    /// * `frame` - The buffer, as the driver handed it over.
    /// * `into`  - Where it is copied.
    ///
    /// # Returns
    ///
    /// How many bytes it is.
    ///
    /// # Errors
    ///
    /// `EIO` for a damaged frame; `EMSGSIZE` for one larger than `into`;
    /// `EINVAL` for an index the driver did not give.
    fn copy(
        &self,
        frame: &RawBuffer,
        into: &mut [u8],
    ) -> std::io::Result<usize> {
        let errno = std::io::Error::from_raw_os_error;
        if frame.flags & BUF_FLAG_ERROR != 0 {
            return Err(errno(libc::EIO));
        }
        let mapped = self
            .mapped
            .get(frame.index as usize)
            .ok_or(errno(libc::EINVAL))?;
        let used = frame.bytesused as usize;
        let into = into.get_mut(..used).ok_or(errno(libc::EMSGSIZE))?;
        into.copy_from_slice(mapped.bytes(used));
        Ok(used)
    }

    /// Gives a buffer back to the device to fill.
    ///
    /// # Arguments
    ///
    /// * `index` - Which buffer.
    ///
    /// # Errors
    ///
    /// What the system said.
    fn give_back(&self, index: u32) -> std::io::Result<()> {
        ask(&self.file, VIDIOC_QBUF, &mut RawBuffer::of(index))
    }

    /// A second descriptor for the device, for what waits on it: the
    /// buffers stay this stream's alone.
    ///
    /// # Returns
    ///
    /// The descriptor.
    ///
    /// # Errors
    ///
    /// What the system said.
    pub fn try_clone_device(&self) -> std::io::Result<File> {
        self.file.try_clone()
    }

    /// How many buffers the stream has.
    ///
    /// # Returns
    ///
    /// How many the driver gave.
    pub fn buffers(&self) -> usize {
        self.mapped.len()
    }
}

impl Drop for Stream {
    /// Stops the stream, before the buffers are unmapped and the device
    /// closed.
    fn drop(&mut self) {
        if self.streaming {
            let mut kind = BUF_TYPE_VIDEO_CAPTURE as libc::c_int;
            let _ = ask(&self.file, VIDIOC_STREAMOFF, &mut kind);
        }
        self.mapped.clear();
    }
}

impl AsRawFd for Stream {
    /// The device's descriptor, readable when a frame is finished.
    ///
    /// # Returns
    ///
    /// It.
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.file.as_raw_fd()
    }
}

/// Makes one of the requests, retrying one a signal interrupted.
///
/// # Arguments
///
/// * `file`    - The device.
/// * `request` - The request number.
/// * `asked`   - What it carries, of the size the number says.
///
/// # Errors
///
/// What the system said.
fn ask<T>(
    file: &File,
    request: libc::c_ulong,
    asked: &mut T,
) -> std::io::Result<()> {
    loop {
        // SAFETY: each request is made with the structure whose size its
        // number carries, laid out as the kernel's, which lives across the
        // call; the descriptor is open.
        if unsafe { libc::ioctl(file.as_raw_fd(), request, asked as *mut T) }
            >= 0
        {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EINTR) {
            return Err(e);
        }
    }
}

/// A nul-padded name as text.
///
/// # Arguments
///
/// * `bytes` - The name.
///
/// # Returns
///
/// It, up to its first nul, anything not UTF-8 replaced.
fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request numbers are the kernel's, as its headers give them on
    /// a 64-bit machine.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn the_request_numbers_are_the_kernels() {
        assert_eq!(VIDIOC_QUERYCAP, 0x8068_5600);
        assert_eq!(VIDIOC_S_FMT, 0xc0d0_5605);
        assert_eq!(VIDIOC_REQBUFS, 0xc014_5608);
        assert_eq!(VIDIOC_QUERYBUF, 0xc058_5609);
        assert_eq!(VIDIOC_QBUF, 0xc058_560f);
        assert_eq!(VIDIOC_DQBUF, 0xc058_5611);
        assert_eq!(VIDIOC_STREAMON, 0x4004_5612);
        assert_eq!(VIDIOC_STREAMOFF, 0x4004_5613);
    }

    /// A four-character code is held first character lowest, and shown
    /// back as it was written.
    #[test]
    fn a_fourcc_is_held_as_v4l2_holds_it() {
        assert_eq!(fourcc(b"GREY"), 0x5945_5247);
        assert_eq!(fourcc_text(fourcc(b"YUYV")), "YUYV");
        assert_eq!(fourcc_text(0x0000_0001), "????");
    }

    /// What is not a V4L2 device is refused when it is asked what it is.
    #[test]
    fn a_file_that_is_not_a_device_is_refused() {
        let device = Device::open("/dev/null").expect("it opens");
        assert!(device.capability().is_err());
    }
}
