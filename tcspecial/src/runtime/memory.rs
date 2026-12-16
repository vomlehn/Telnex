//! Locking tcspecial's memory into RAM, and what a shortage of memory does.
//!
//! The child that runs the nodes locks everything it has and everything it
//! will have with `mlockall`, before it loads a configuration, so that every
//! buffer is real once it is made: a shortage is then a failure to load,
//! not a process killed mid-pass when a buffer is first written. The
//! supervisor locks nothing. `--no-memlock` asks for no lock, in any
//! simulation mode.
//!
//! A lock can fail at two moments. The call itself fails, or not, the same
//! for every configuration: it locks what the process has mapped before any
//! is loaded. That is said in the log, the startup summary and every
//! beacon's memory flag (see `runtime::vehicle_status`), and the
//! configuration runs unlocked, in every simulation mode, since a vehicle
//! that would not start for want of a setting would be lost for want of
//! it, and a desk run is to do what a vehicle does.
//!
//! Once the lock has succeeded, what is made later is locked as it is made,
//! and memory that cannot be had -- a buffer, any thread -- is the
//! second moment. [`Allocator`] is tcspecial's allocator, which ends the
//! child at once when an allocation fails, saying how many bytes it was,
//! with [`supervisor::SHORT`] in flight -- so that the supervisor gives the
//! configuration up and starts a fresh child on the one beneath, or, for the
//! command line's, which has none, starts it again unlocked -- and the
//! fatal status in a simulated run. A fresh process, because what a failed
//! load took is not reliably handed back and stays locked.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

use tcsprotocol::simulate::Mode;
use tcsprotocol::ProcessMemory;

use crate::runtime::supervisor;

/// The status the child ends with when memory runs out:
/// [`supervisor::SHORT`] in flight, and [`supervisor::FATAL`] once [`lock`]
/// has been told the mode is `simulate: some` or `all`.
static SHORT_STATUS: tcsos::local::Local<AtomicI32> =
    tcsos::local::Local::new(AtomicI32::new(supervisor::SHORT), || {
        AtomicI32::new(supervisor::SHORT)
    });

/// Whether [`lock`] locked the process's memory, which [`ran_out`] says
/// with the limit: a shortage in a locked process is most often the limit
/// on what it may lock, not the machine's memory.
static LOCKED: AtomicBool = AtomicBool::new(false);

/// What became of the lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Locked {
    /// Everything the process has, and will have, is locked.
    Locked,
    /// `--no-memlock` asked for no lock.
    NotAsked,
    /// The lock failed, and the vehicle runs unlocked: why.
    Unlocked(String),
}

/// Locks the process's memory, unless `--no-memlock` asked it not to.
///
/// # Arguments
///
/// * `asked` - False where `--no-memlock` was given.
/// * `mode`  - The simulation mode, which decides what memory that runs
///             out later ends the child with: see [`supervisor::SHORT`].
///
/// # Returns
///
/// What became of the lock, which [`crate::runtime::vehicle_status`] is
/// told too, for the beacons.
pub fn lock(asked: bool, mode: Mode) -> Locked {
    if !mode.is_flight() {
        SHORT_STATUS.store(supervisor::FATAL, Ordering::Relaxed);
    }
    let locked = if !asked {
        Locked::NotAsked
    } else {
        match tcsos::memory::lock_all() {
            Ok(()) => Locked::Locked,
            Err(error) => Locked::Unlocked(refusal(error)),
        }
    };
    crate::runtime::vehicle_status::set_memory_locked(locked == Locked::Locked);
    LOCKED.store(locked == Locked::Locked, Ordering::Relaxed);
    locked
}

/// Says why a lock failed, and what to do about it.
///
/// # Arguments
///
/// * `error` - What `mlockall` failed with.
///
/// # Returns
///
/// A sentence naming the limit, how much is mapped and what to change.
fn refusal(error: std::io::Error) -> String {
    refusal_with(
        &error,
        tcsos::memory::lock_limit(),
        Some(tcsos::memory::figures().mapped).filter(|&m| m > 0),
        crate::flight_checks::is_debug_build(),
    )
}

/// What a release build is made to lock within: the 8 MiB a desktop
/// distribution lets a user lock. A release build that maps more is a fault
/// in tcspecial, which `make memory-check` is there to catch.
pub const RELEASE_FITS: u64 = 8 << 20;

/// Says why a lock failed, and what to do about it, from the figures.
///
/// A debug build is told to be a release build or to go without the lock,
/// rather than to have the limit raised: it maps about 1 MiB more than a
/// release build, which locks within [`RELEASE_FITS`], and it never flies,
/// so the limit it meets is a desk's.
///
/// A release build is never told to raise the limit past what it is made
/// for. It is told which of three it met: a limit below [`RELEASE_FITS`],
/// which is to be given that much; a build that maps more than the limit
/// though the limit is that much, which is a fault in tcspecial to report;
/// or a refusal that the figures do not explain.
///
/// # Arguments
///
/// * `error`  - What `mlockall` failed with.
/// * `limit`  - The limit on what the process may lock, in bytes, where it
///              is known.
/// * `mapped` - What the process has mapped, in bytes, where it is known.
/// * `debug`  - Whether this is a debug build.
///
/// # Returns
///
/// A sentence naming the limit, how much is mapped and what to change.
fn refusal_with(
    error: &std::io::Error,
    limit: Option<u64>,
    mapped: Option<u64>,
    debug: bool,
) -> String {
    let sizes = match (limit, mapped) {
        (Some(limit), Some(mapped)) => format!(
            ": the limit on what it may lock is {} and it has {} mapped",
            kib(limit),
            kib(mapped)
        ),
        (Some(limit), None) => {
            format!(": the limit on what it may lock is {}", kib(limit))
        }
        _ => String::new(),
    };
    if debug {
        format!(
            "its memory cannot be locked into RAM ({error}){sizes}. This is \
             a debug build, which maps about 1 MiB more than a release \
             build: build tcspecial with cargo build --release, or give \
             --no-memlock to run without the lock"
        )
    } else {
        let what = match (limit, mapped) {
            (Some(limit), _) if limit < RELEASE_FITS => {
                "The limit is below the 8192 KiB a release build is made to \
                 lock within: give it at least that -- LimitMEMLOCK=8M in its \
                 systemd unit, ulimit -l 8192 in the shell that starts it"
            }
            (Some(limit), Some(mapped)) if mapped > limit => {
                "This release build maps more than the 8192 KiB it is made to \
                 lock within, which is a fault in tcspecial: report it, with \
                 this message"
            }
            _ => {
                "The limit does not explain the refusal, which the system \
                 made for a reason of its own, given in brackets above"
            }
        };
        format!(
            "its memory cannot be locked into RAM ({error}){sizes}. {what}; \
             or give --no-memlock to run without the lock"
        )
    }
}

/// A size in bytes, as KiB.
///
/// # Arguments
///
/// * `bytes` - The size, `u64::MAX` for no limit.
///
/// # Returns
///
/// The size in whole KiB, as `N KiB`, or `unlimited`.
fn kib(bytes: u64) -> String {
    if bytes == u64::MAX {
        "unlimited".to_string()
    } else {
        format!("{} KiB", bytes / 1024)
    }
}

/// How much memory the whole process has, as QUERY_THREADS tells the ground.
///
/// Allocates nothing, since it is asked from the loop: see
/// `tcsos::memory::figures`. A figure that cannot be read is nought.
///
/// # Returns
///
/// What is mapped, resident and locked, the limit on what may be, and
/// where what is mapped is.
pub fn now() -> ProcessMemory {
    let figures = tcsos::memory::figures();
    ProcessMemory {
        mapped: figures.mapped,
        resident: figures.resident,
        locked: figures.locked,
        lock_limit: tcsos::memory::lock_limit().unwrap_or(0),
        code: figures.code,
        libraries: figures.libraries,
        main_stack: figures.main_stack,
        heap_in_use: figures.heap_in_use,
        heap_free: figures.heap_free,
        large_blocks: figures.large_blocks,
    }
}

/// What tcspecial's allocator has handed out and not had back, in bytes:
/// what is asked for, not what the system allocator rounds it up to.
///
/// One atomic, added to and taken from by every allocation, so that what a
/// node makes as it is built can be told apart from the rest: see
/// `runtime::system`. The loop allocates nothing, so it costs the loop
/// nothing.
static IN_USE: AtomicUsize = AtomicUsize::new(0);

/// What tcspecial's allocator has handed out and not had back.
///
/// # Returns
///
/// The bytes; nought in a test, whose allocator is not tcspecial's.
pub fn in_use() -> usize {
    IN_USE.load(Ordering::Relaxed)
}

/// tcspecial's allocator: the system's, ending the process when it fails.
///
/// The standard library aborts when an allocation fails, which a
/// supervisor cannot tell from a crash. This ends the child with the
/// status that says what happened, and says how many bytes were asked for,
/// without allocating to say it.
pub struct Allocator;

// SAFETY: every call is the system allocator's, with what it returns,
// except that a null it returns ends the process rather than being returned.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let at = System.alloc(layout);
        if at.is_null() {
            ran_out(layout.size());
        }
        IN_USE.fetch_add(layout.size(), Ordering::Relaxed);
        at
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let at = System.alloc_zeroed(layout);
        if at.is_null() {
            ran_out(layout.size());
        }
        IN_USE.fetch_add(layout.size(), Ordering::Relaxed);
        at
    }

    unsafe fn realloc(
        &self,
        ptr: *mut u8,
        layout: Layout,
        new_size: usize,
    ) -> *mut u8 {
        let at = System.realloc(ptr, layout, new_size);
        if at.is_null() {
            ran_out(new_size);
        }
        IN_USE.fetch_add(new_size, Ordering::Relaxed);
        IN_USE.fetch_sub(layout.size(), Ordering::Relaxed);
        at
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        IN_USE.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

/// Ends the process because memory could not be had, saying so on its
/// error output.
///
/// Allocates nothing, since there may be nothing to allocate: the message
/// is written from the stack, and the process ends without running what an
/// orderly exit would, which might allocate.
///
/// # Arguments
///
/// * `bytes` - How many bytes were asked for.
pub fn ran_out(bytes: usize) -> ! {
    let mut said = [0u8; 512];
    let limit = if LOCKED.load(Ordering::Relaxed) {
        tcsos::memory::lock_limit()
    } else {
        None
    };
    let at = shortage(bytes, limit, &mut said);
    tcsos::memory::say_and_end(
        &said[..at],
        SHORT_STATUS.load(Ordering::Relaxed),
    )
}

/// Writes what [`ran_out`] says, without allocating.
///
/// # Arguments
///
/// * `bytes` - How many bytes were asked for.
/// * `limit` - The limit on what the process may lock, in bytes, where its
///             memory is locked; `None` where it is not, or the limit
///             cannot be read.
/// * `said`  - Where it is written; what does not fit is left out.
///
/// # Returns
///
/// How many bytes of `said` it took.
fn shortage(bytes: usize, limit: Option<u64>, said: &mut [u8]) -> usize {
    let mut at = 0;
    let mut put = |text: &[u8]| {
        let room = said.len() - at;
        let take = text.len().min(room);
        said[at..at + take].copy_from_slice(&text[..take]);
        at += take;
    };
    put(b"tcspecial: memory ran out: ");
    put(digits(bytes).as_slice());
    put(
        b" bytes could not be had, so this configuration cannot run here \
          as it is",
    );
    if let Some(limit) = limit {
        put(b". Its memory is locked into RAM, and the most it may lock is ");
        if limit == u64::MAX {
            put(b"unlimited");
        } else {
            put(digits((limit / 1024) as usize).as_slice());
            put(b" KiB");
        }
        put(b". Give the configuration less to hold (a smaller \
              thread_stack, fewer nodes); or r");
        // RAISE_THE_LIMIT is a sentence of its own elsewhere, so its first
        // letter is a capital, which here follows "or".
        put(&tcsos::memory::RAISE_THE_LIMIT.as_bytes()[1..]);
        put(b"; or give --no-memlock to run without the lock");
    }
    put(b"\n");
    at
}

/// A number in decimal, without allocating.
///
/// # Arguments
///
/// * `number` - The number.
///
/// # Returns
///
/// Its digits.
fn digits(mut number: usize) -> Digits {
    let mut out = Digits {
        bytes: [0; 20],
        len: 0,
    };
    let mut backwards = [0u8; 20];
    let mut n = 0;
    loop {
        backwards[n] = b'0' + (number % 10) as u8;
        n += 1;
        number /= 10;
        if number == 0 {
            break;
        }
    }
    for at in 0..n {
        out.bytes[at] = backwards[n - 1 - at];
    }
    out.len = n;
    out
}

/// A number's decimal digits, held on the stack.
struct Digits {
    /// The digits, most significant first.
    bytes: [u8; 20],
    /// How many of `bytes` are digits.
    len: usize,
}

impl Digits {
    /// The digits.
    fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A debug build whose lock is refused is told to be a release build
    /// or to go without the lock, and not to raise the limit, and a release
    /// build is not told of a debug build. Before, both were told to raise
    /// it.
    #[test]
    fn a_refused_lock_says_what_this_build_should_do() {
        let error = std::io::Error::from(std::io::ErrorKind::OutOfMemory);
        let mib = 1024 * 1024;
        let debug = refusal_with(&error, Some(8 * mib), Some(9 * mib), true);
        assert!(debug.contains("debug build"), "{debug}");
        assert!(debug.contains("--release"), "{debug}");
        assert!(debug.contains("--no-memlock"), "{debug}");
        assert!(debug.contains("8192 KiB"), "{debug}");
        assert!(debug.contains("9216 KiB"), "{debug}");
        assert!(!debug.contains(tcsos::memory::RAISE_THE_LIMIT), "{debug}");

        let release = refusal_with(&error, Some(8 * mib), Some(6 * mib), false);
        assert!(!release.contains("debug build"), "{release}");
    }

    /// The process's figures are what tcsos reads, with the limit beside
    /// them.
    #[test]
    fn the_process_memory_is_read() {
        let memory = now();
        assert!(memory.mapped > 0, "{memory:?}");
        assert!(memory.mapped >= memory.resident, "{memory:?}");
        assert!(memory.lock_limit > 0, "{memory:?}");
    }

    /// A number is written in decimal, from nought to the largest.
    #[test]
    fn a_number_is_written_in_decimal() {
        for number in [0, 7, 10, 4096, 123_456_789, usize::MAX] {
            assert_eq!(
                digits(number).as_slice(),
                number.to_string().as_bytes()
            );
        }
    }

    /// No lock asked for is none taken, in any mode.
    #[test]
    fn no_lock_asked_for_is_none_taken() {
        for mode in [Mode::None, Mode::Some, Mode::All] {
            assert_eq!(lock(false, mode), Locked::NotAsked, "{mode}");
        }
    }

    /// A shortage in a locked process says the limit on what it may lock
    /// and what to change; in one that is not locked, only the shortage.
    #[test]
    fn a_shortage_says_the_lock_limit_and_what_to_change() {
        let mut buffer = [0u8; 512];
        let at = shortage(65536, Some(8192 * 1024), &mut buffer);
        let said = std::str::from_utf8(&buffer[..at]).expect("text");
        assert!(said.contains("65536 bytes could not be had"), "{said}");
        assert!(said.contains("may lock is 8192 KiB"), "{said}");
        assert!(said.contains("thread_stack"), "{said}");
        assert!(said.contains("LimitMEMLOCK"), "{said}");
        assert!(said.contains("--no-memlock"), "{said}");
        assert!(said.contains("; or raise the limit -- "), "{said}");
        assert!(said.ends_with("--no-memlock to run without the lock\n"));

        let at = shortage(65536, None, &mut buffer);
        let said = std::str::from_utf8(&buffer[..at]).expect("text");
        assert!(!said.contains("LimitMEMLOCK"), "{said}");
        assert!(said.ends_with("as it is\n"), "{said}");
    }

    /// A lock refused in a release build says what limit it was held to
    /// and which of the three it met, and never asks for more than the
    /// 8 MiB a release build is made for. Before, every refusal asked for
    /// an unlimited limit.
    #[test]
    fn a_refused_lock_says_what_to_change() {
        let error = std::io::Error::from(std::io::ErrorKind::OutOfMemory);
        for (limit, mapped, meant) in [
            (Some(1 << 20), Some(6 << 20), "ulimit -l 8192"),
            (Some(RELEASE_FITS), Some(9 << 20), "a fault in tcspecial"),
            (Some(RELEASE_FITS), Some(6 << 20), "does not explain"),
            (None, None, "does not explain"),
        ] {
            let said = refusal_with(&error, limit, mapped, false);
            assert!(said.contains(meant), "{limit:?} {mapped:?}: {said}");
            assert!(said.contains("--no-memlock"), "{said}");
            assert!(!said.contains("infinity"), "{said}");
            assert!(!said.contains("unlimited"), "{said}");
        }
    }
}
