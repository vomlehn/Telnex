//! Event devices through the kernel's evdev interface, and the dummy ones
//! made through `uinput`.
//!
//! What a node does with an event device -- which axes, in what order, how
//! a value is said on the wire -- is the node's. This is the kernel's part
//! alone: the ioctls that say whether a device has an absolute axis and
//! what the axis holds now, laid out as `linux/input.h` has them, and the
//! ones that make an event device through `uinput`, which tcs-sim and the
//! tests use to make a dummy device. Linux alone.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;

use crate::linux::wait::{Source, Waitable};

/// `EV_SYN`, the type of the event that ends a report.
const EV_SYN: u16 = 0x00;
/// `EV_ABS`, the type of an absolute axis's event.
const EV_ABS: u16 = 0x03;
/// `SYN_REPORT`, the code of the event that ends a report.
const SYN_REPORT: u16 = 0x00;
/// `ABS_MAX`: the greatest absolute axis code.
pub const ABS_MAX: u16 = 0x3f;
/// The longest name a `uinput` device may be given, its nul included.
const UINPUT_MAX_NAME_SIZE: usize = 80;
/// `BUS_VIRTUAL`, the bus a device made through `uinput` says it is on.
const BUS_VIRTUAL: u16 = 0x06;

/// `_IOC_READ`, the direction of an ioctl that reads.
const IOC_READ: libc::c_ulong = 2;
/// `_IOC_WRITE`, the direction of an ioctl that writes.
const IOC_WRITE: libc::c_ulong = 1;

/// An ioctl's request number, as `_IOC` in `asm-generic/ioctl.h` makes it.
///
/// # Arguments
///
/// * `dir`  - Its direction: [`IOC_READ`], [`IOC_WRITE`], or nought.
/// * `kind` - Its type letter, `'E'` for evdev and `'U'` for uinput.
/// * `nr`   - Its number within the type.
/// * `size` - The size of what it carries.
///
/// # Returns
///
/// The request number.
const fn ioc(
    dir: libc::c_ulong,
    kind: u8,
    nr: libc::c_ulong,
    size: usize,
) -> libc::c_ulong {
    (dir << 30)
        | ((size as libc::c_ulong) << 16)
        | ((kind as libc::c_ulong) << 8)
        | nr
}

/// `EVIOCGABS(abs)`: what an absolute axis holds now, and its range.
///
/// # Arguments
///
/// * `code` - The axis's code.
///
/// # Returns
///
/// The request number.
const fn eviocgabs(code: u16) -> libc::c_ulong {
    ioc(
        IOC_READ,
        b'E',
        0x40 + code as libc::c_ulong,
        std::mem::size_of::<libc::input_absinfo>(),
    )
}

/// `EVIOCGBIT(EV_ABS, 8)`: which absolute axes a device has, a bit each.
const EVIOCGBIT_ABS: libc::c_ulong =
    ioc(IOC_READ, b'E', 0x20 + EV_ABS as libc::c_ulong, 8);
/// `UI_DEV_CREATE`.
const UI_DEV_CREATE: libc::c_ulong = ioc(0, b'U', 1, 0);
/// `UI_DEV_DESTROY`.
const UI_DEV_DESTROY: libc::c_ulong = ioc(0, b'U', 2, 0);
/// `UI_DEV_SETUP`.
const UI_DEV_SETUP: libc::c_ulong = ioc(
    IOC_WRITE,
    b'U',
    3,
    std::mem::size_of::<libc::uinput_setup>(),
);
/// `UI_ABS_SETUP`.
const UI_ABS_SETUP: libc::c_ulong = ioc(
    IOC_WRITE,
    b'U',
    4,
    std::mem::size_of::<libc::uinput_abs_setup>(),
);
/// `UI_SET_EVBIT`.
const UI_SET_EVBIT: libc::c_ulong =
    ioc(IOC_WRITE, b'U', 100, std::mem::size_of::<libc::c_int>());
/// `UI_SET_ABSBIT`.
const UI_SET_ABSBIT: libc::c_ulong =
    ioc(IOC_WRITE, b'U', 103, std::mem::size_of::<libc::c_int>());
/// How long a name `UI_GET_SYSNAME` is given room for.
const SYSNAME_BYTES: usize = 64;
/// `UI_GET_SYSNAME(64)`: the name the kernel gave the input device.
const UI_GET_SYSNAME: libc::c_ulong = ioc(IOC_READ, b'U', 44, SYSNAME_BYTES);

/// What an absolute axis holds, as the device states it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbsInfo {
    /// Its value now.
    pub value: i32,
    /// The least value it can take.
    pub minimum: i32,
    /// The greatest value it can take.
    pub maximum: i32,
}

/// An event device, open for reading its axes.
///
/// Its queue of events is never read: an axis is read as it stands, with
/// [`EventDevice::axis`], and the kernel drops events from a full queue,
/// which costs nothing. May be used from several threads at once, each call
/// being one ioctl.
#[derive(Debug)]
pub struct EventDevice {
    /// The open device.
    file: File,
}

impl EventDevice {
    /// Opens an event device for reading, without waiting on it.
    ///
    /// # Arguments
    ///
    /// * `path` - The device: `/dev/input/eventN`, or a link to one.
    ///
    /// # Returns
    ///
    /// The open device.
    ///
    /// # Errors
    ///
    /// The open's error.
    pub fn open(path: &str) -> std::io::Result<EventDevice> {
        use std::os::unix::fs::OpenOptionsExt;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)?;
        Ok(EventDevice { file })
    }

    /// Says whether the device has an absolute axis.
    ///
    /// Asked separately from [`EventDevice::axis`] because `EVIOCGABS` answers
    /// for any axis of a device that has any, with noughts for one it lacks.
    ///
    /// # Arguments
    ///
    /// * `code` - The axis's code, at most [`ABS_MAX`].
    ///
    /// # Returns
    ///
    /// Whether the device says it has it.
    ///
    /// # Errors
    ///
    /// The ioctl's error.
    pub fn has_axis(&self, code: u16) -> std::io::Result<bool> {
        let mut bits: u64 = 0;
        // SAFETY: the device is open for the call, and the request writes
        // the eight bytes it was given room for.
        if unsafe {
            libc::ioctl(self.file.as_raw_fd(), EVIOCGBIT_ABS, &mut bits)
        } < 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(code <= ABS_MAX && bits & (1 << code) != 0)
    }

    /// Reads what an absolute axis holds now, and its range.
    ///
    /// # Arguments
    ///
    /// * `code` - The axis's code, at most [`ABS_MAX`].
    ///
    /// # Returns
    ///
    /// The axis's value and range.
    ///
    /// # Errors
    ///
    /// The ioctl's error: `ENODEV` where the device has gone.
    pub fn axis(&self, code: u16) -> std::io::Result<AbsInfo> {
        // SAFETY: plain integers, for which nought is a value.
        let mut info: libc::input_absinfo = unsafe { std::mem::zeroed() };
        // SAFETY: the device is open for the call, and the request writes
        // one input_absinfo, which is what it is given.
        if unsafe {
            libc::ioctl(
                self.file.as_raw_fd(),
                eviocgabs(code & ABS_MAX),
                &mut info,
            )
        } < 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(AbsInfo {
            value: info.value,
            minimum: info.minimum,
            maximum: info.maximum,
        })
    }

    /// Makes a second handle on the same open device.
    ///
    /// # Returns
    ///
    /// The new handle.
    ///
    /// # Errors
    ///
    /// The duplication's error.
    pub fn try_clone(&self) -> std::io::Result<EventDevice> {
        Ok(EventDevice {
            file: self.file.try_clone()?,
        })
    }
}

impl Waitable for EventDevice {
    fn source(&self) -> Source {
        self.file.source()
    }
}

/// An absolute axis a `uinput` device is made with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MadeAxis {
    /// Its code, at most [`ABS_MAX`].
    pub code: u16,
    /// The least value it states it can take.
    pub minimum: i32,
    /// The greatest value it states it can take.
    pub maximum: i32,
}

/// An event device made through the kernel's `uinput`: a dummy device,
/// which lives while this holds it.
///
/// For tcs-sim and the tests, which play a hand controller's far end. Only
/// absolute axes, which is all an `evdev` node reads. May be moved between
/// threads; one thread at a time sets its axes.
#[derive(Debug)]
pub struct Uinput {
    /// `/dev/uinput`, open for writing, through which the device is made,
    /// moved and destroyed.
    file: File,
    /// The event device the kernel made: `/dev/input/eventN`.
    event: String,
}

impl Uinput {
    /// Makes an event device with absolute axes.
    ///
    /// # Arguments
    ///
    /// * `name` - Its name, fewer than 80 bytes: one beginning `tcs-sim` is
    ///            what makes it a dummy device to tcspecial.
    /// * `axes` - Its axes, each with the range it states, each starting at
    ///            its minimum.
    ///
    /// # Returns
    ///
    /// The device, made.
    ///
    /// # Errors
    ///
    /// The error of whichever step failed: opening `/dev/uinput`, which is
    /// root's unless tcs-helpers' `bin/mkuinput` gave it to the user, or one
    /// of the ioctls; `InvalidInput` for a name too long.
    pub fn create(name: &str, axes: &[MadeAxis]) -> std::io::Result<Uinput> {
        if name.len() >= UINPUT_MAX_NAME_SIZE || name.contains('\0') {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "the name {name:?} is not one a uinput device can have: \
                     it must be fewer than {UINPUT_MAX_NAME_SIZE} bytes, \
                     with no nul"
                ),
            ));
        }
        let file = OpenOptions::new().write(true).open("/dev/uinput")?;
        let fd = file.as_raw_fd();
        let int = |request: libc::c_ulong, value: libc::c_int| {
            // SAFETY: the file is open for the call, and these requests take
            // an integer by value.
            if unsafe { libc::ioctl(fd, request, value) } < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        };
        int(UI_SET_EVBIT, libc::c_int::from(EV_ABS))?;
        for axis in axes {
            int(UI_SET_ABSBIT, libc::c_int::from(axis.code))?;
            // SAFETY: plain integers, for which nought is a value.
            let mut setup: libc::uinput_abs_setup =
                unsafe { std::mem::zeroed() };
            setup.code = axis.code;
            setup.absinfo.value = axis.minimum;
            setup.absinfo.minimum = axis.minimum;
            setup.absinfo.maximum = axis.maximum;
            // SAFETY: the file is open, and the request reads the one
            // uinput_abs_setup it is given.
            if unsafe { libc::ioctl(fd, UI_ABS_SETUP, &setup) } < 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        // SAFETY: plain integers and bytes, for which nought is a value.
        let mut setup: libc::uinput_setup = unsafe { std::mem::zeroed() };
        setup.id.bustype = BUS_VIRTUAL;
        for (to, from) in setup.name.iter_mut().zip(name.bytes()) {
            *to = from as libc::c_char;
        }
        // SAFETY: the file is open, and the request reads the one
        // uinput_setup it is given.
        if unsafe { libc::ioctl(fd, UI_DEV_SETUP, &setup) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: the file is open, and the request takes nothing.
        if unsafe { libc::ioctl(fd, UI_DEV_CREATE) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // The device exists from here, so a failure from here destroys it,
        // which dropping the half-made value does.
        let mut made = Uinput {
            file,
            event: String::new(),
        };
        made.event = made.event_device()?;
        Ok(made)
    }

    /// Finds the event device the kernel made for this input device.
    ///
    /// Its node is made before `UI_DEV_CREATE` returns, devtmpfs waiting
    /// for it, so it is there to be found without waiting.
    ///
    /// # Returns
    ///
    /// Its path, `/dev/input/eventN`.
    ///
    /// # Errors
    ///
    /// The ioctl's error, or `NotFound` where the input device has no event
    /// device.
    fn event_device(&self) -> std::io::Result<String> {
        let mut name = [0u8; SYSNAME_BYTES];
        // SAFETY: the file is open, and the request writes at most the
        // bytes it was given room for.
        if unsafe {
            libc::ioctl(
                self.file.as_raw_fd(),
                UI_GET_SYSNAME,
                name.as_mut_ptr(),
            )
        } < 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        let input = String::from_utf8_lossy(&name[..end]).into_owned();
        let dir = format!("/sys/devices/virtual/input/{input}");
        for entry in std::fs::read_dir(&dir)? {
            let file_name = entry?.file_name();
            let file_name = file_name.to_string_lossy();
            if file_name.starts_with("event") {
                return Ok(format!("/dev/input/{file_name}"));
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{dir} has no event device"),
        ))
    }

    /// Waits until this process can open the event device for reading.
    ///
    /// The kernel makes the device node root's, and udev gives it to the
    /// user a moment later, by the rule tcs-helpers' `bin/mkuinput` adds: a
    /// reader that opens it first is refused. So its directory is watched
    /// with inotify for a change to the owner or the mode of a file in it,
    /// which is how udev's change is announced, and the node is opened after
    /// each; no pause, and no wait once it opens. The directory and not the
    /// node, because inotify watches only what the watcher may read, which
    /// the node is not until udev has given it over.
    ///
    /// # Arguments
    ///
    /// * `patience` - How long udev is given.
    ///
    /// # Errors
    ///
    /// The last open's error where the time ran out first, or the error of
    /// setting up the watch.
    pub fn wait_until_readable(
        &self,
        patience: std::time::Duration,
    ) -> std::io::Result<()> {
        use std::os::fd::{FromRawFd, OwnedFd};
        // SAFETY: no arguments that point anywhere; a descriptor, or -1.
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: a descriptor just made, owned by nothing else.
        let watcher = unsafe { OwnedFd::from_raw_fd(fd) };
        let directory = std::path::Path::new(&self.event)
            .parent()
            .unwrap_or(std::path::Path::new("/dev/input"));
        let path =
            std::ffi::CString::new(directory.as_os_str().as_encoded_bytes())
                .map_err(|e| {
                    std::io::Error::new(std::io::ErrorKind::InvalidInput, e)
                })?;
        // Watched before the first open is tried, so that a change made
        // between the two is not missed.
        // SAFETY: the descriptor is open and the path is nul-terminated.
        if unsafe {
            libc::inotify_add_watch(
                watcher.as_raw_fd(),
                path.as_ptr(),
                libc::IN_ATTRIB,
            )
        } < 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let deadline = std::time::Instant::now() + patience;
        loop {
            let refused = match File::open(&self.event) {
                Ok(_) => return Ok(()),
                Err(e) => e,
            };
            let left =
                deadline.saturating_duration_since(std::time::Instant::now());
            let mut set = [crate::linux::wait::Watch::new(
                watcher.source(),
                crate::linux::wait::Ready::READ,
            )];
            if left.is_zero()
                || crate::linux::wait::wait(&mut set, Some(left))? == 0
            {
                return Err(refused);
            }
            // What changed is not needed, only that something did: read
            // the events away so that the next wait waits for a new one.
            let mut events = [0u8; 1024];
            // SAFETY: the descriptor is open, and at most the bytes given
            // room for are written.
            unsafe {
                libc::read(
                    watcher.as_raw_fd(),
                    events.as_mut_ptr().cast(),
                    events.len(),
                )
            };
        }
    }

    /// The event device the kernel made, for a reader to open.
    ///
    /// # Returns
    ///
    /// Its path, `/dev/input/eventN`.
    pub fn path(&self) -> &str {
        &self.event
    }

    /// Sets absolute axes, as one report.
    ///
    /// # Arguments
    ///
    /// * `values` - Each axis's code and its new value.
    ///
    /// # Errors
    ///
    /// The write's error.
    pub fn set(&mut self, values: &[(u16, i32)]) -> std::io::Result<()> {
        for &(code, value) in values {
            self.event(EV_ABS, code, value)?;
        }
        self.event(EV_SYN, SYN_REPORT, 0)
    }

    /// Writes one event, the kernel giving it its time.
    ///
    /// # Arguments
    ///
    /// * `kind`  - Its type.
    /// * `code`  - Its code.
    /// * `value` - Its value.
    ///
    /// # Errors
    ///
    /// The write's error.
    fn event(
        &mut self,
        kind: u16,
        code: u16,
        value: i32,
    ) -> std::io::Result<()> {
        // SAFETY: plain integers, for which nought is a value.
        let mut event: libc::input_event = unsafe { std::mem::zeroed() };
        event.type_ = kind;
        event.code = code;
        event.value = value;
        // SAFETY: an input_event is plain data, viewed as its own bytes for
        // as long as the borrow lasts.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (&event as *const libc::input_event).cast::<u8>(),
                std::mem::size_of::<libc::input_event>(),
            )
        };
        self.file.write_all(bytes)
    }
}

impl Drop for Uinput {
    /// Destroys the event device, which closing `/dev/uinput` would do as
    /// well: said, so that it is gone when this is.
    fn drop(&mut self) {
        // SAFETY: the file is open, and the request takes nothing. A failure
        // leaves the close to destroy it.
        unsafe { libc::ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request numbers are those `linux/input.h` and `linux/uinput.h`
    /// give on a 64-bit machine.
    #[test]
    fn the_request_numbers_are_the_kernels() {
        assert_eq!(eviocgabs(0), 0x8018_4540);
        assert_eq!(eviocgabs(0x28), 0x8018_4568);
        assert_eq!(EVIOCGBIT_ABS, 0x8008_4523);
        assert_eq!(UI_DEV_CREATE, 0x5501);
        assert_eq!(UI_DEV_DESTROY, 0x5502);
        assert_eq!(UI_DEV_SETUP, 0x405c_5503);
        assert_eq!(UI_ABS_SETUP, 0x401c_5504);
        assert_eq!(UI_SET_EVBIT, 0x4004_5564);
        assert_eq!(UI_SET_ABSBIT, 0x4004_5567);
        assert_eq!(UI_GET_SYSNAME, 0x8040_552c);
    }

    /// A name a uinput device cannot have is refused before anything is
    /// opened.
    #[test]
    fn a_name_too_long_is_refused() {
        let long = "x".repeat(UINPUT_MAX_NAME_SIZE);
        let err = Uinput::create(&long, &[]).expect_err("too long");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    }
}
