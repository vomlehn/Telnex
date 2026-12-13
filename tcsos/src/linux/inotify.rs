//! An inotify instance: what says a file or a directory's files changed,
//! for whatever would otherwise look now and then. Shared by everything in
//! tcsos that watches files, so that the calls are made in one place.
//!
//! Each instance counts against `fs.inotify.max_user_instances`, and each
//! watch against `fs.inotify.max_user_watches`.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::Path;

/// An inotify instance, its reads never waiting: readable once a change it
/// watches for has come.
#[derive(Debug)]
pub(crate) struct Inotify(OwnedFd);

impl Inotify {
    /// An instance watching nothing yet.
    ///
    /// # Returns
    ///
    /// It.
    ///
    /// # Errors
    ///
    /// What the system said: commonly, that this user has as many
    /// instances as `fs.inotify.max_user_instances` allows.
    pub(crate) fn new() -> std::io::Result<Inotify> {
        // SAFETY: a new descriptor is asked for, with the flags documented
        // for it.
        let fd = unsafe {
            libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC)
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: a descriptor inotify_init1 has just made, which nothing
        // else owns.
        Ok(Inotify(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    /// Watches a file or a directory for the events in `mask`.
    ///
    /// # Arguments
    ///
    /// * `path` - What to watch: a directory watches its files.
    /// * `mask` - The inotify events, such as `libc::IN_OPEN`.
    ///
    /// # Errors
    ///
    /// What the system said: commonly, that the path cannot be read, or
    /// that this user has as many watches as allowed. A path with a nul in
    /// it is refused.
    pub(crate) fn watch(&self, path: &Path, mask: u32) -> std::io::Result<()> {
        let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
            .map_err(|e| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, e)
            })?;
        // SAFETY: the descriptor is open and the name is nul-terminated and
        // lives across the call, which copies it.
        if unsafe {
            libc::inotify_add_watch(self.0.as_raw_fd(), name.as_ptr(), mask)
        } < 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    /// Forgets every change so far, so that this is readable again only
    /// once there is another.
    pub(crate) fn forget(&self) {
        // Room for several events at once; what they say is not needed,
        // only that they came, and a read takes whole events.
        let mut events = [0u8; 1024];
        // SAFETY: a read into a buffer that lives across the call, from a
        // descriptor this owns, whose reads do not wait.
        while unsafe {
            libc::read(
                self.0.as_raw_fd(),
                events.as_mut_ptr().cast(),
                events.len(),
            )
        } > 0
        {}
    }
}

impl AsRawFd for Inotify {
    /// The instance's descriptor, which a wait sleeps on.
    ///
    /// # Returns
    ///
    /// It.
    fn as_raw_fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}
