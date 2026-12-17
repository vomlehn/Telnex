//! What a process is told by the system about the processes it starts.

/// Everything the standard library's `process` has, which on Linux is the
/// interface: what is below is what it does not have.
pub use std::process::*;

/// The signal a process was ended by, where a signal ended it.
///
/// # Arguments
///
/// * `status` - How the process ended.
///
/// # Returns
///
/// The signal's number; `None` where the process exited.
pub fn ended_by(status: &ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;

    status.signal()
}

/// Sends a process SIGTERM, which asks it to stop, as a service manager
/// does. The standard library's `Child::kill` sends SIGKILL, which does not
/// ask.
///
/// # Arguments
///
/// * `pid` - The process.
///
/// # Errors
///
/// What the system said: commonly, that there is no such process.
pub fn terminate(pid: u32) -> std::io::Result<()> {
    signal(pid, libc::SIGTERM)
}

/// Sends a process SIGKILL, for a process known only by its id: one a
/// program started started.
///
/// # Arguments
///
/// * `pid` - The process.
///
/// # Errors
///
/// What the system said.
pub fn kill(pid: u32) -> std::io::Result<()> {
    signal(pid, libc::SIGKILL)
}

/// Sends a process a signal.
///
/// # Arguments
///
/// * `pid`    - The process.
/// * `signal` - The signal.
///
/// # Errors
///
/// What the system said.
fn signal(pid: u32, signal: libc::c_int) -> std::io::Result<()> {
    let pid = libc::pid_t::try_from(pid)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    // SAFETY: kill takes a process id and a signal number by value.
    if unsafe { libc::kill(pid, signal) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Has a program be started with a limit on what it may lock into memory,
/// soft and hard, for a test of a lock refused.
///
/// # Arguments
///
/// * `command` - How the program is to be started.
/// * `bytes`   - The limit.
pub fn limit_locked_memory(command: &mut std::process::Command, bytes: u64) {
    use std::os::unix::process::CommandExt;

    // SAFETY: setrlimit lowers a limit of the child's, between fork and
    // exec, and allocates nothing.
    unsafe {
        command.pre_exec(move || {
            let limit = libc::rlimit {
                rlim_cur: bytes as libc::rlim_t,
                rlim_max: bytes as libc::rlim_t,
            };
            if libc::setrlimit(libc::RLIMIT_MEMLOCK, &limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// A pipe whose ends every program this process starts inherits, as a
/// process inherits what its supervisor hands it: made without
/// close-on-exec, which is what makes it inherited. For a test that the
/// descriptors a program was handed survive what it does.
///
/// # Returns
///
/// The read end and the write end, and the write end's descriptor number,
/// as the program it is handed to sees it.
///
/// # Errors
///
/// What the system said.
pub fn inherited_pipe() -> std::io::Result<(std::fs::File, std::fs::File, i32)>
{
    use std::os::fd::FromRawFd;

    let mut ends = [0 as libc::c_int; 2];
    // SAFETY: a pipe into an array of two.
    if unsafe { libc::pipe(ends.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: two descriptors pipe has just made, which nothing else owns.
    unsafe {
        Ok((
            std::fs::File::from_raw_fd(ends[0]),
            std::fs::File::from_raw_fd(ends[1]),
            ends[1],
        ))
    }
}

/// Has a function be run as the process exits normally: for a test
/// process's tidying, which the standard library has no hook for.
///
/// # Arguments
///
/// * `run` - What to run: it takes nothing, returns nothing and must not
///           unwind.
pub fn at_exit(run: extern "C" fn()) {
    // SAFETY: atexit is given a function that takes nothing, returns
    // nothing and never unwinds, which is all it asks.
    unsafe {
        libc::atexit(run);
    }
}

/// The starts of programs under way in this process: each holds it shared
/// while it runs, and [`after_spawns`] holds it alone.
static SPAWNS: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// Starts a program, as [`Command::spawn`] does, so that [`after_spawns`]
/// can wait for it.
///
/// A program is started by copying this process, and the copy holds every
/// descriptor this one had until it runs the program, which closes them. A
/// device another thread has just closed is still held open, and its lock
/// still held, by the copy for that moment. Spawn returns only once the
/// program runs or has failed to, so a start made through here has let go
/// of every copy by the time it returns.
///
/// # Arguments
///
/// * `command` - What to start.
///
/// # Returns
///
/// The program, running.
///
/// # Errors
///
/// What [`Command::spawn`] says.
pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    let _starting = starting();
    command.spawn()
}

/// Holds the gate [`after_spawns`] waits on, for one start of a program:
/// for a start that does not go through [`spawn`], such as
/// `crate::linux::child::run`'s. The start must return only once the
/// program runs or has failed to, as `posix_spawn` and [`Command::spawn`]
/// do.
///
/// # Returns
///
/// The hold, let go of when dropped.
pub(crate) fn starting() -> Starting {
    // A poisoned lock guards nothing: a start that panicked has ended.
    let held = SPAWNS.read().unwrap_or_else(|e| e.into_inner());
    #[cfg(test)]
    STARTING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Starting { _held: held }
}

/// A start of a program under way: [`SPAWNS`] held shared, let go of when
/// this is dropped.
pub(crate) struct Starting {
    /// The shared hold on [`SPAWNS`].
    _held: std::sync::RwLockReadGuard<'static, ()>,
}

impl Drop for Starting {
    /// Counts the start as ended, for the tests, before the hold is let go
    /// of.
    fn drop(&mut self) {
        #[cfg(test)]
        STARTING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// How many starts of programs are under way, for the tests: changed only
/// while [`SPAWNS`] is held shared, so a holder of it alone always reads
/// nought.
#[cfg(test)]
pub(crate) static STARTING: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Holds off every start of a program while it is held, waiting first for
/// those under way to finish: for measuring what this process maps, which a
/// start changes for as long as it lasts. glibc's `posix_spawn` maps a
/// stack for the new process of 32 KiB and its arguments, and unmaps it
/// once the program runs; a measurement made meanwhile would count it, now
/// and then, as tcs-memory once found.
///
/// # Returns
///
/// The hold, let go of when dropped.
pub(crate) fn no_starts() -> std::sync::RwLockWriteGuard<'static, ()> {
    SPAWNS.write().unwrap_or_else(|e| e.into_inner())
}

/// Starts a program through [`spawn`] and waits for it to end, as
/// [`Command::status`] does.
///
/// # Arguments
///
/// * `command` - What to run.
///
/// # Returns
///
/// How it ended.
///
/// # Errors
///
/// What starting it or waiting for it says.
pub fn status(command: &mut Command) -> std::io::Result<ExitStatus> {
    spawn(command)?.wait()
}

/// Starts a program through [`spawn`] and keeps what it writes, as
/// [`Command::output`] does: its standard output and error are piped
/// unless the command already says where they go.
///
/// # Arguments
///
/// * `command` - What to run.
///
/// # Returns
///
/// How it ended, and what it wrote.
///
/// # Errors
///
/// What starting it or waiting for it says.
pub fn output(command: &mut Command) -> std::io::Result<Output> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    spawn(command)?.wait_with_output()
}

/// Waits until every start of a program that [`spawn`] has under way has
/// finished, so that no copy of this process holds a descriptor it had
/// when the wait began.
pub fn after_spawns() {
    drop(SPAWNS.write().unwrap_or_else(|e| e.into_inner()));
}

/// A child's end, as something a thread can sleep on: a pidfd, readable
/// once the child has ended. It does not reap the child, so the [`Child`]
/// it was made from still gives how it ended.
#[derive(Debug)]
pub struct EndWatch {
    /// The pidfd.
    fd: std::os::fd::OwnedFd,
}

impl EndWatch {
    /// Watches a child for its end.
    ///
    /// # Arguments
    ///
    /// * `child` - The child, not yet waited for: its id names it until
    ///             then, and no other process can take the id.
    ///
    /// # Returns
    ///
    /// The watch.
    ///
    /// # Errors
    ///
    /// What the system said: a kernel older than 5.3 has no pidfds.
    pub fn of(child: &Child) -> std::io::Result<EndWatch> {
        use std::os::fd::FromRawFd;

        let pid = libc::pid_t::try_from(child.id()).map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a process id beyond what the system counts to",
            )
        })?;
        // SAFETY: pidfd_open takes a process id and flags, and returns a
        // new descriptor or -1; nothing is borrowed.
        let fd = unsafe {
            libc::syscall(libc::SYS_pidfd_open, pid, libc::PIDFD_NONBLOCK)
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: a descriptor pidfd_open has just made, owned by nothing
        // else; it fits a c_int, as every descriptor does.
        let fd = unsafe { std::os::fd::OwnedFd::from_raw_fd(fd as i32) };
        Ok(EndWatch { fd })
    }

    /// Sleeps until the child has ended, or for `most` at most.
    ///
    /// # Arguments
    ///
    /// * `most` - How long at most; `None` for as long as it takes.
    ///
    /// # Returns
    ///
    /// Whether it has ended.
    ///
    /// # Errors
    ///
    /// What the system said, a signal's interruption excepted, which
    /// waits again for what is left.
    pub fn wait(
        &self,
        most: Option<std::time::Duration>,
    ) -> std::io::Result<bool> {
        use crate::linux::wait::{wait, Ready, Waitable, Watch};

        let until = most.map(|most| std::time::Instant::now() + most);
        loop {
            let left = until.map(|until| {
                until.saturating_duration_since(std::time::Instant::now())
            });
            let mut set = [Watch::new(self.source(), Ready::READ)];
            match wait(&mut set, left) {
                Ok(0) => return Ok(false),
                Ok(_) => return Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

impl EndWatch {
    /// Sends the child SIGKILL through the pidfd, which names it alone:
    /// once it has been waited for, its id may be another process's, and
    /// this reaches nothing.
    ///
    /// # Errors
    ///
    /// What the system said: commonly, that it has ended already.
    pub fn kill(&self) -> std::io::Result<()> {
        use std::os::fd::AsRawFd;

        // SAFETY: pidfd_send_signal takes the pidfd, the signal, no
        // siginfo and no flags; nothing is borrowed past the call.
        let sent = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                self.fd.as_raw_fd(),
                libc::SIGKILL,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        };
        if sent < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

impl std::os::fd::AsRawFd for EndWatch {
    /// The pidfd, readable once the child has ended: what a wait sleeps
    /// on, through [`crate::linux::wait::Waitable`].
    ///
    /// # Returns
    ///
    /// It.
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.fd.as_raw_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A watch sleeps while the child runs and wakes once it ends, without
    /// reaping it: the child still says how it ended.
    #[test]
    fn an_end_watch_wakes_when_the_child_ends() {
        let mut child = spawn(Command::new("cat").stdin(Stdio::piped()))
            .expect("cat starts");
        let watch = EndWatch::of(&child).expect("a pidfd");
        assert!(
            !watch.wait(Some(Duration::ZERO)).expect("it waits"),
            "cat ends only when its input does"
        );
        drop(child.stdin.take());
        assert!(watch.wait(None).expect("it waits"), "cat has ended");
        assert!(child.wait().expect("reaped").success());
    }

    /// A kill through the watch ends the child, and its end wakes the
    /// watch.
    #[test]
    fn an_end_watch_kills_its_child() {
        let mut child = spawn(Command::new("cat").stdin(Stdio::piped()))
            .expect("cat starts");
        let watch = EndWatch::of(&child).expect("a pidfd");
        watch.kill().expect("killed");
        assert!(watch.wait(None).expect("it waits"), "cat has ended");
        let status = child.wait().expect("reaped");
        assert_eq!(ended_by(&status), Some(libc::SIGKILL));
    }

    /// Waiting for the starts under way returns at once with none, and a
    /// start made through the gate runs.
    #[test]
    fn the_gate_lets_a_start_through() {
        after_spawns();
        let ran = status(&mut Command::new("true")).expect("true runs");
        assert!(ran.success());
        after_spawns();
    }
}
