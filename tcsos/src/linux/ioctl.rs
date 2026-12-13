//! ioctl request numbers, made as the kernel's `asm-generic/ioctl.h` makes
//! them, for the modules that ask a device something by ioctl. One place,
//! so that the layout of a request number is written once.

/// `_IOC_READ`, the direction of an ioctl that reads.
pub(crate) const IOC_READ: libc::c_ulong = 2;
/// `_IOC_WRITE`, the direction of an ioctl that writes.
pub(crate) const IOC_WRITE: libc::c_ulong = 1;

/// An ioctl's request number, as `_IOC` makes it.
///
/// # Arguments
///
/// * `dir`  - Its direction: [`IOC_READ`], [`IOC_WRITE`], both or'd, or
///            nought.
/// * `kind` - Its type letter: `'E'` for evdev, `'U'` for uinput, `'='`
///            for a PTP clock.
/// * `nr`   - Its number within the type.
/// * `size` - The size of what it carries.
///
/// # Returns
///
/// The request number.
pub(crate) const fn ioc(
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
