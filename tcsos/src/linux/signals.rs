//! The two signals that ask a program to stop, SIGINT and SIGTERM, taken by
//! a thread that waits for them rather than by a handler.
//!
//! What a program does with a stop is its own: this is only the four things
//! it needs of the system to take one reliably. They are blocked in every
//! thread, so that one sent stays pending in the process until something
//! takes it; one thread takes them; a program can ask whether one is
//! pending; and the thread that is to exit can give them back their default
//! action, so that one arriving then ends it rather than being lost. See
//! tcspecial's `runtime::signals`, which is what they are for.

use std::os::fd::{FromRawFd, OwnedFd};

use super::wait::{wait, Ready, Waitable, Wakeup, Watch};

/// The two signals, as a set.
///
/// # Returns
///
/// SIGINT and SIGTERM.
fn stop_signals() -> libc::sigset_t {
    // SAFETY: a set made empty and then given two signals, on the stack.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGINT);
        libc::sigaddset(&mut set, libc::SIGTERM);
        set
    }
}

/// Blocks the two stop signals in the calling thread, and so in every
/// thread it makes after.
///
/// To be called before any thread is made: one made before does not
/// inherit the block.
pub fn block() {
    let set = stop_signals();
    // SAFETY: blocking signals in the calling thread, with a set that lives
    // across the call.
    unsafe {
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut())
    };
}

/// The stop signals, for the one thread that takes them: it sleeps until
/// one comes or another thread ends the taking, and looks at nothing by the
/// clock.
///
/// Any thread may call any of its functions at any time.
#[derive(Debug)]
pub struct Stops {
    /// Readable while a stop signal is pending. It is only waited on: the
    /// signal itself is taken with `sigtimedwait`.
    arrived: OwnedFd,
    /// Poked to end the taking, and never drained, so that it stays ended.
    ended: Wakeup,
}

impl Stops {
    /// Makes ready to take the stop signals, which [`block`] must have
    /// blocked already: one that is not blocked is never pending.
    ///
    /// # Returns
    ///
    /// What [`Stops::take`] takes them with.
    ///
    /// # Errors
    ///
    /// What the system said where a descriptor cannot be made, such as
    /// there being no more to have.
    pub fn new() -> std::io::Result<Stops> {
        let set = stop_signals();
        // SAFETY: a new descriptor is asked for, with a set that lives
        // across the call and the flags documented for it.
        let fd = unsafe {
            libc::signalfd(-1, &set, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK)
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Stops {
            // SAFETY: a descriptor signalfd has just made, which nothing
            // else owns.
            arrived: unsafe { OwnedFd::from_raw_fd(fd) },
            ended: Wakeup::new()?,
        })
    }

    /// Takes one stop signal, sleeping until one comes.
    ///
    /// Once the taking has been ended, a signal is left pending, for
    /// [`pending`] to see, rather than taken.
    ///
    /// # Returns
    ///
    /// The signal's number, which a shell adds 128 to for the status of a
    /// process a signal ended; `None` once [`Stops::end`] has been called.
    pub fn take(&self) -> Option<i32> {
        loop {
            let mut either = [
                Watch::new(self.ended.source(), Ready::READ),
                Watch::new(self.arrived.source(), Ready::READ),
            ];
            // An interrupted wait is waited again. With two descriptors
            // this owns, and so are open, it fails in no other way.
            if wait(&mut either, None).is_err() {
                continue;
            }
            if either[0].got.any() {
                return None;
            }
            if let Some(taken) = take_pending() {
                return Some(taken);
            }
        }
    }

    /// Ends the taking: a [`Stops::take`] under way returns at once, and so
    /// does every later one.
    pub fn end(&self) {
        self.ended.poke();
    }
}

/// Takes one stop signal if one is pending, without waiting.
///
/// # Returns
///
/// The signal's number; `None` where none is pending.
fn take_pending() -> Option<i32> {
    let set = stop_signals();
    // SAFETY: a timeout of nothing, made of two integers.
    let at_once: libc::timespec = unsafe { std::mem::zeroed() };
    // SAFETY: asking with a set and a timeout that live across the call; no
    // information about the signal is asked for.
    let taken =
        unsafe { libc::sigtimedwait(&set, std::ptr::null_mut(), &at_once) };
    (taken > 0).then_some(taken)
}

/// Whether a stop signal is pending: sent, and not yet taken.
///
/// # Returns
///
/// `true` where SIGINT or SIGTERM is pending.
pub fn pending() -> bool {
    // SAFETY: asking which signals are pending, into a set on the stack.
    unsafe {
        let mut pending: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut pending);
        libc::sigpending(&mut pending);
        libc::sigismember(&pending, libc::SIGINT) == 1
            || libc::sigismember(&pending, libc::SIGTERM) == 1
    }
}

/// Gives the two stop signals their default action, which ends the
/// process, and unblocks them in the calling thread.
///
/// The other threads keep their block, so a stop sent to the process is
/// handed to this one; one pending is handed over as the block is lifted.
pub fn default_and_unblock() {
    let set = stop_signals();
    // SAFETY: setting two signals to their default action, which installs
    // no handler, and unblocking them in the calling thread, with a set that
    // lives across the call.
    unsafe {
        libc::signal(libc::SIGINT, libc::SIG_DFL);
        libc::signal(libc::SIGTERM, libc::SIG_DFL);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
    }
}

/// Sends SIGTERM to the calling thread, as a stop sent to the process is
/// handed to the one thread without the block. For a test of what a stop
/// does.
pub fn terminate_this_thread() {
    // SAFETY: a signal sent to the calling thread.
    unsafe {
        libc::pthread_kill(libc::pthread_self(), libc::SIGTERM);
    }
}

/// SIGTERM's number, for a test that a process was ended by it.
pub const TERMINATE: i32 = libc::SIGTERM;

/// Runs something with the two stop signals blocked in the calling thread,
/// and puts back what was blocked before: for a test of what a program
/// started from such a thread inherits.
///
/// # Arguments
///
/// * `run` - What to run.
///
/// # Returns
///
/// What it returned.
pub fn with_stops_blocked<T>(run: impl FnOnce() -> T) -> T {
    let set = stop_signals();
    // SAFETY: sets this thread's own mask, with sets on this stack, and puts
    // back what was there before.
    let before = unsafe {
        let mut before: libc::sigset_t = std::mem::zeroed();
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, &mut before);
        before
    };
    let out = run();
    // SAFETY: as above.
    unsafe {
        libc::pthread_sigmask(libc::SIG_SETMASK, &before, std::ptr::null_mut())
    };
    out
}

/// The flag a stop signal sets, once [`set_flag_on_stop`] has named one.
static FLAG: std::sync::OnceLock<&'static std::sync::atomic::AtomicBool> =
    std::sync::OnceLock::new();

/// What a stop signal does once [`set_flag_on_stop`] has named a flag:
/// sets it and returns, which is all a handler may safely do.
///
/// # Arguments
///
/// * `_signal` - Which signal it was.
extern "C" fn set_flag(_signal: libc::c_int) {
    if let Some(flag) = FLAG.get() {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Has either stop signal set a flag, by a handler, where no thread takes
/// them: for a program, or a test, that has not called [`block`].
///
/// # Arguments
///
/// * `flag` - What a stop sets. The first flag named is the one set.
pub fn set_flag_on_stop(flag: &'static std::sync::atomic::AtomicBool) {
    let _ = FLAG.set(flag);
    // SAFETY: the handler does one thing -- an atomic store -- which is
    // async-signal-safe. `signal` is used rather than `sigaction` because
    // that is all this needs.
    unsafe {
        let handler = set_flag as *const () as libc::sighandler_t;
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGTERM, handler);
    }
}

/// The signals that ask a program with a window to quit, noted as they come:
/// see [`note_quits`]. Any thread may ask it anything at any time.
#[derive(Debug)]
pub struct Quits {
    /// The number of the last that came; nought until one has.
    signalled: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Where each writes a byte as it comes, for a wait to sleep on.
    arrived: std::os::unix::net::UnixStream,
}

impl Quits {
    /// Says which signal has come.
    ///
    /// # Returns
    ///
    /// Its number; nought until one has.
    pub fn signal(&self) -> usize {
        self.signalled.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Sleeps until a signal has come: for a thread that has nothing else to
    /// do, which tells the program's event loop.
    pub fn wait(&self) {
        use std::io::Read;

        let mut byte = [0u8; 1];
        // A read that is interrupted is taken up again. One of a socket
        // whose other end each handler keeps open fails in no other way.
        while self.signal() == 0 {
            let _ = (&self.arrived).read(&mut byte);
        }
    }
}

/// Has the signals that ask a program with a window to quit -- SIGHUP,
/// SIGINT and SIGTERM -- be noted rather than end it, so that its event
/// loop can stop what it runs and clear what it made first; and a second,
/// should that take too long, end it at once.
///
/// # Arguments
///
/// * `second` - What a second ends the program with.
///
/// # Returns
///
/// What says that one has come, and sleeps until one does.
///
/// # Errors
///
/// Why a signal could not be handled, naming it.
pub fn note_quits(second: i32) -> Result<Quits, String> {
    use signal_hook::{flag, low_level::pipe};
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::sync::Arc;

    let came = Arc::new(AtomicBool::new(false));
    let signalled = Arc::new(AtomicUsize::new(0));
    let (arrived, arriving) = UnixStream::pair().map_err(|e| {
        format!("cannot make what signals are waited on by: {e}")
    })?;
    for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
        // The exit first: it looks at whether a signal had already come,
        // and the first one is to find that none had. The byte last: what it
        // wakes finds the number there.
        flag::register_conditional_shutdown(signal, second, came.clone())
            .and_then(|_| flag::register(signal, came.clone()))
            .and_then(|_| {
                flag::register_usize(signal, signalled.clone(), signal as usize)
            })
            .and_then(|_| pipe::register(signal, arriving.try_clone()?))
            .map_err(|e| format!("cannot handle signal {signal}: {e}"))?;
    }
    Ok(Quits { signalled, arrived })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Ending the taking wakes the thread that sleeps in it, and no later
    /// take sleeps.
    #[test]
    fn ending_wakes_the_thread_that_takes() {
        let stops = Arc::new(Stops::new().expect("made ready"));
        let taking = stops.clone();
        let taker = std::thread::spawn(move || taking.take());
        stops.end();
        assert_eq!(taker.join().expect("it ends"), None);
        assert_eq!(stops.take(), None, "it stays ended");
    }

    /// A stop signal wakes the take, which gives it once; and one that
    /// comes after the taking is ended is left pending, to be seen.
    ///
    /// Sent to this test's own thread, which has both blocked, so that no
    /// other test sees them, and taken before the test ends.
    #[test]
    fn a_stop_is_taken_once_and_left_pending_after_the_end() {
        with_stops_blocked(|| {
            let stops = Stops::new().expect("made ready");
            terminate_this_thread();
            assert_eq!(stops.take(), Some(TERMINATE));
            assert!(!pending(), "it was taken");

            stops.end();
            terminate_this_thread();
            assert_eq!(stops.take(), None);
            assert!(pending(), "it was taken after the end");
            assert_eq!(take_pending(), Some(TERMINATE));
        });
    }

    /// A quit signal wakes what sleeps until one comes, and says which it
    /// was.
    ///
    /// SIGHUP, sent to the process once, which no other test here sends.
    #[test]
    fn a_quit_signal_ends_the_wait_for_one() {
        let quits = Arc::new(note_quits(1).expect("they can be handled"));
        assert_eq!(quits.signal(), 0);
        let waiting = quits.clone();
        let waiter = std::thread::spawn(move || waiting.wait());
        // SAFETY: a signal sent to this process, handled above.
        unsafe { libc::raise(libc::SIGHUP) };
        waiter.join().expect("it ends");
        assert_eq!(quits.signal(), libc::SIGHUP as usize);
    }
}
