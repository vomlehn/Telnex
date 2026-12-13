//! What the TCS programs ask of the file system that the standard library
//! does not give, or gives only by allocating.

/// Everything the standard library's `fs` has, which on Linux is the
/// interface: what is below is what it does not have.
pub use std::fs::*;

use std::ffi::CStr;
use std::path::Path;

/// The most bytes a path can have, its nul included: room enough for a
/// buffer that holds any path the system takes.
pub const PATH_BYTES: usize = libc::PATH_MAX as usize;

/// The most bytes one name in a directory can have, its nul included: a
/// path's last component.
pub const NAME_BYTES: usize = libc::NAME_MAX as usize + 1;

/// Renames a file, from names already nul-terminated, without allocating.
///
/// The standard library's `rename` makes a C string of each path, on the
/// stack where it is short and on the heap where it is not; this is for a
/// caller that must not allocate however long its names are.
///
/// # Arguments
///
/// * `from` - The file's name.
/// * `to`   - Its new name.
///
/// # Errors
///
/// What the system said.
pub fn rename_c(from: &CStr, to: &CStr) -> std::io::Result<()> {
    // SAFETY: both are nul-terminated buffers that outlive the call.
    if unsafe { libc::rename(from.as_ptr(), to.as_ptr()) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Whether this process may run the program at a path.
///
/// # Arguments
///
/// * `program` - The path.
///
/// # Returns
///
/// `true` where it may: the file is executable by this user.
pub fn may_run(program: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;

    let Ok(name) = std::ffi::CString::new(program.as_os_str().as_bytes())
    else {
        return false;
    };
    // SAFETY: a nul-terminated name that outlives the call.
    unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 }
}

/// Sets a file's mode, its permission bits.
///
/// # Arguments
///
/// * `path` - The file.
/// * `mode` - The bits, as `chmod` takes them: 0o755.
///
/// # Errors
///
/// What the system said.
pub fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

/// A file's mode, its permission bits.
///
/// # Arguments
///
/// * `path` - The file.
///
/// # Returns
///
/// The bits, as `chmod` takes them.
///
/// # Errors
///
/// What the system said.
pub fn mode(path: &Path) -> std::io::Result<u32> {
    use std::os::unix::fs::PermissionsExt;

    Ok(std::fs::metadata(path)?.permissions().mode() & 0o7777)
}

/// Whether a lock was taken, by [`lock_one_byte`].
#[derive(Debug)]
pub enum Taken {
    /// It was, and is held for as long as the file is open.
    Yes,
    /// Another open of the file holds it.
    Elsewhere,
    /// The file cannot be locked, the system says why: a file system or a
    /// driver without locks.
    Cannot(std::io::Error),
}

/// Takes the byte at `at` of `file` for this open of it, without waiting:
/// an open file description lock, which the standard library's whole-file
/// `try_lock` cannot give, held by this open and not by the process, so
/// that two opens of one I2C bus can hold two of its addresses.
///
/// # Arguments
///
/// * `file` - The open file, opened for writing.
/// * `at`   - Which byte.
///
/// # Returns
///
/// Whether it was taken.
pub fn lock_one_byte(file: &std::fs::File, at: u16) -> Taken {
    use std::os::fd::AsRawFd;

    // SAFETY: flock is plain data, for which zero is a valid value.
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as libc::c_short;
    lock.l_whence = libc::SEEK_SET as libc::c_short;
    lock.l_start = libc::off_t::from(at);
    lock.l_len = 1;
    // l_pid stays nought, as an open file description lock requires.
    //
    // SAFETY: F_OFD_SETLK on a descriptor `file` holds open, with a pointer
    // to a flock that lives across the call.
    let said =
        unsafe { libc::fcntl(file.as_raw_fd(), libc::F_OFD_SETLK, &lock) };
    if said == 0 {
        return Taken::Yes;
    }
    let e = std::io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::EWOULDBLOCK) | Some(libc::EACCES) => Taken::Elsewhere,
        _ => Taken::Cannot(e),
    }
}

/// Whether a file is a device: a character or a block device.
///
/// # Arguments
///
/// * `meta` - What the file system says of the file.
///
/// # Returns
///
/// `true` where it is one.
pub fn is_device(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::FileTypeExt;

    meta.file_type().is_char_device() || meta.file_type().is_block_device()
}

/// Makes a named pipe, readable and writable by this user alone. Linux
/// alone: for a test of a node on a pipe.
///
/// # Arguments
///
/// * `path` - Where.
///
/// # Errors
///
/// What the system said.
pub fn make_fifo(path: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;

    let name = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    // SAFETY: a NUL-terminated path alive for the call.
    if unsafe { libc::mkfifo(name.as_ptr(), 0o600) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Opens a device for reading and writing, without its becoming this
/// process's controlling terminal.
///
/// A device that is a tty -- a real serial port, or a pty made to simulate
/// one -- becomes the controlling terminal of a process that opens it
/// without `O_NOCTTY`, and then a read from a background process group
/// raises SIGTTIN and a hangup raises SIGHUP: a program stopped or killed
/// for reasons that have nothing to do with its device.
///
/// # Arguments
///
/// * `path`  - The device.
/// * `read`  - Whether it is opened for reading.
/// * `write` - Whether it is opened for writing.
///
/// # Returns
///
/// The device, open.
///
/// # Errors
///
/// What the system said.
pub fn open_device(
    path: &Path,
    read: bool,
    write: bool,
) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;

    std::fs::OpenOptions::new()
        .read(read)
        .write(write)
        .custom_flags(libc::O_NOCTTY)
        .open(path)
}

/// What kind of file something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A directory.
    Directory,
    /// An ordinary file.
    File,
    /// A named pipe.
    Pipe,
    /// A socket.
    Socket,
    /// A block device.
    BlockDevice,
    /// A character device.
    CharDevice,
    /// A symbolic link, or anything else.
    Other,
}

/// What kind of file the file system says something is.
///
/// # Arguments
///
/// * `meta` - What the file system says of it.
///
/// # Returns
///
/// Its kind.
pub fn kind_of(meta: &std::fs::Metadata) -> Kind {
    use std::os::unix::fs::FileTypeExt;

    let kind = meta.file_type();
    if kind.is_dir() {
        Kind::Directory
    } else if kind.is_file() {
        Kind::File
    } else if kind.is_fifo() {
        Kind::Pipe
    } else if kind.is_socket() {
        Kind::Socket
    } else if kind.is_block_device() {
        Kind::BlockDevice
    } else if kind.is_char_device() {
        Kind::CharDevice
    } else {
        Kind::Other
    }
}

/// The device number of a character device.
///
/// # Arguments
///
/// * `meta` - What the file system says of the file.
///
/// # Returns
///
/// Its device number, major and minor together as the kernel packs them;
/// `None` where it is not a character device.
pub fn device_number(meta: &std::fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;

    (kind_of(meta) == Kind::CharDevice).then(|| meta.rdev())
}

/// Makes a symbolic link, for a test of a tree of files with one in it.
pub use std::os::unix::fs::symlink;

/// Whether a path names a file, following links: what std's
/// `Path::is_file` says, asked of this file system.
///
/// # Arguments
///
/// * `path` - The path.
///
/// # Returns
///
/// `true` for a file; `false` for anything else, or nothing.
pub fn is_file(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok_and(|found| found.is_file())
}

/// Whether a path names a directory, following links: what std's
/// `Path::is_dir` says, asked of this file system.
///
/// # Arguments
///
/// * `path` - The path.
///
/// # Returns
///
/// `true` for a directory; `false` for anything else, or nothing.
pub fn is_dir(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok_and(|found| found.is_dir())
}

/// Whether a path names a symbolic link, not following it: what std's
/// `Path::is_symlink` says, asked of this file system.
///
/// # Arguments
///
/// * `path` - The path.
///
/// # Returns
///
/// `true` for a link; `false` for anything else, or nothing.
pub fn is_symlink(path: impl AsRef<Path>) -> bool {
    symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
}

/// Whether anything is at a path, following links: what std's
/// `Path::exists` says, asked of this file system.
///
/// # Arguments
///
/// * `path` - The path.
///
/// # Returns
///
/// `true` where something is; `false` where nothing is, or it cannot be
/// told.
pub fn path_exists(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok()
}

/// What a [`DirWatch`] wakes for: a change to the files in its
/// directories, as inotify reports one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changes {
    /// A file's owner, mode or other attributes, such as udev's handing a
    /// device node over.
    Attributes,
    /// A file made, written to, moved in or out, or removed.
    Contents,
}

impl Changes {
    /// The inotify events this is.
    ///
    /// # Returns
    ///
    /// Their mask.
    fn mask(self) -> u32 {
        match self {
            Changes::Attributes => libc::IN_ATTRIB,
            Changes::Contents => {
                libc::IN_CLOSE_WRITE
                    | libc::IN_MODIFY
                    | libc::IN_CREATE
                    | libc::IN_DELETE
                    | libc::IN_MOVED_FROM
                    | libc::IN_MOVED_TO
            }
        }
    }
}

/// Directories watched for a change to the files in them, so that a
/// thread waiting for something to happen to a file sleeps until it might
/// have, rather than looking now and then.
#[derive(Debug)]
pub struct DirWatch {
    /// The inotify instance.
    inotify: crate::linux::inotify::Inotify,
}

impl DirWatch {
    /// Starts watching.
    ///
    /// A directory and not a file in it, because inotify watches only what
    /// the watcher may read, and a file may be made, removed or given over
    /// while it is waited for.
    ///
    /// # Arguments
    ///
    /// * `dirs`    - The directories.
    /// * `changes` - What to wake for.
    ///
    /// # Returns
    ///
    /// The watch.
    ///
    /// # Errors
    ///
    /// What the system said: a directory that cannot be read, or no room
    /// for another watch.
    pub fn new(dirs: &[&Path], changes: Changes) -> std::io::Result<DirWatch> {
        let inotify = crate::linux::inotify::Inotify::new()?;
        for dir in dirs {
            inotify.watch(dir, changes.mask())?;
        }
        Ok(DirWatch { inotify })
    }

    /// Tries `attempt` until it gives something, sleeping between tries
    /// until a change comes, for `patience` at most. Tried first before any
    /// wait, and the watch was set up before that, so a change made between
    /// the two is not missed.
    ///
    /// # Arguments
    ///
    /// * `patience` - How long at most.
    /// * `attempt`  - One try: what it got, or `None` for not yet.
    ///
    /// # Returns
    ///
    /// What `attempt` gave, or `None` where the time ran out first.
    ///
    /// # Errors
    ///
    /// What the system said where a wait failed.
    pub fn until<T>(
        &self,
        patience: std::time::Duration,
        mut attempt: impl FnMut() -> Option<T>,
    ) -> std::io::Result<Option<T>> {
        use crate::linux::wait::{wait, Ready, Waitable, Watch};

        let deadline = std::time::Instant::now() + patience;
        loop {
            if let Some(got) = attempt() {
                return Ok(Some(got));
            }
            let left =
                deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            let mut set = [Watch::new(self.inotify.source(), Ready::READ)];
            match wait(&mut set, Some(left)) {
                Ok(0) => return Ok(None),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
            // So that the next wait waits for a new change.
            self.inotify.forget();
        }
    }
}
