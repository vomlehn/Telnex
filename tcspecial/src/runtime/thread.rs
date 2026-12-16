//! How every thread tcspecial runs on is made: named, with a small stack,
//! and measured.
//!
//! The standard library gives a thread two mebibytes of stack, which a node
//! never comes near: a node's buffers are made at startup, not on its stack.
//! A stack that size is memory that is reserved, and once the process locks
//! its memory, locked, for nothing, once for every node. So each node's
//! thread is given the configuration's `thread_stack` instead, 64 KiB where
//! it says nothing, and tcspecial's own threads -- its signals, commands,
//! beacons and segsend -- a fixed stack each, [`service_stack`], sized to
//! the deepest that thread goes: the commands thread the most. Every thread
//! the
//! flight software runs on is made here, so that none is made with the
//! standard library's default by being made somewhere else.
//!
//! Every thread is measured: as it starts, it fills the part of its stack
//! it has not used with a pattern, and how deep it has been since is how
//! much of the pattern is gone, which QUERY_THREADS tells the ground (see
//! [`stacks`]). The figure is a little more than the thread used, never
//! less: the few hundred bytes nearest where the filling started are left
//! as they were, and a thread that writes the pattern itself, which only a
//! value of exactly those eight bytes does, is counted as not having been
//! there. Filling costs a thread its whole stack in memory, which locking
//! the process's memory costs it anyway.
//!
//! Every thread allocates from one malloc arena, the main thread's: see
//! [`one_arena`].
//!
//! The signal thread is made before any configuration is read; every node's
//! thread is made after [`set_stack`]. The main thread's stack is the
//! kernel's, sized by `ulimit -s` or a systemd unit's `LimitSTACK` when the
//! process starts, and is measured from [`watch_main`] on.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use tcsos::thread::{Builder, JoinHandle};
use tcsprotocol::{NodeId, ThreadRole, ThreadStack, NO_NODE};

// The stacks tcspecial's own threads are given, in bytes. Each is two and
// a half times the deepest its thread goes in tcspecial's tests in a debug
// build, which goes deeper than a release build, rounded up to a multiple
// of 16 KiB. Measured 2026-12-07, debug and release: signals 6.8 and 6.0
// KiB, beacons 20.2 and 8.9, segsend 11.2 and 7.4, commands 22.4 and 22.0;
// a RESTART, which runs tcsload and reads its answer in the commands
// thread, 15.5 and 14.2 (`runtime::load`'s test holds it to the stack).
// The commands thread went 101 KiB deep while it read configurations
// itself, before tcsload did. The beacons thread is deepest when a segment
// of the telemetry log fills and is handed to segsend, which went 101 KiB
// deep while a segment's name was a whole path's buffer, copied from frame
// to frame; see `crate::segsend`. The same in every build, so that what a
// vehicle locks is what the desk measured.

/// The signals thread's stack, in bytes.
pub const SIGNALS_STACK: usize = 32 * 1024;
/// The beacons thread's stack, in bytes.
pub const BEACONS_STACK: usize = 64 * 1024;
/// The segsend thread's stack, in bytes.
pub const SEGSEND_STACK: usize = 32 * 1024;
/// The commands thread's stack, in bytes: the deepest of the four.
pub const COMMANDS_STACK: usize = 64 * 1024;

/// The stack one of tcspecial's own threads is given.
///
/// # Arguments
///
/// * `role` - The thread's role: not a node's or a ground link's, which
///            are given [`stack`].
///
/// # Returns
///
/// Its stack, in bytes: the commands thread's for a role this build has no
/// figure for, the most any is given.
pub fn service_stack(role: ThreadRole) -> usize {
    match role {
        ThreadRole::Signals => SIGNALS_STACK,
        ThreadRole::Beacons => BEACONS_STACK,
        ThreadRole::Segsend => SEGSEND_STACK,
        _ => COMMANDS_STACK,
    }
}

/// How much of the main thread's stack below where [`watch_main`] is called
/// is filled, in bytes: two and a half times the deepest it went in the
/// tests, 31.2 KiB debug and 51.5 release, measured 2026-12-07, rounded up
/// as the others are. The kernel grows that stack as it is used, up to
/// `ulimit -s`, so filling all it may grow to would make all of it real,
/// and locked.
const MAIN_FILLED: usize = 144 * 1024;

/// What a stack is filled with: eight bytes no pointer or count a thread
/// keeps is likely to be, "tcsstack" in ASCII.
const PATTERN: u64 = u64::from_be_bytes(*b"tcsstack");

/// How much of a stack nearest the frame that fills it is left unfilled,
/// in bytes: more than the 128 bytes below the stack pointer a function
/// that calls nothing may keep its variables in, which filling must not
/// overwrite.
const UNFILLED: usize = 1024;

/// The stack each node's thread made from here on is given, in bytes.
///
/// Set once a configuration is chosen, from its `thread_stack`, which
/// `tcsprotocol` holds to at least `THREAD_STACK_LEAST`.
static STACK_BYTES: tcsos::local::Local<AtomicUsize> = tcsos::local::Local::new(
    AtomicUsize::new(tcsprotocol::THREAD_STACK_DEFAULT as usize),
    || AtomicUsize::new(tcsprotocol::THREAD_STACK_DEFAULT as usize),
);

/// A measured thread.
struct Watched {
    /// Which thread, so that it can take itself out when it ends.
    key: u64,
    /// What the thread is for, and its node, as the ground is told.
    role: ThreadRole,
    /// The node it belongs to, or [`NO_NODE`].
    node: NodeId,
    /// The stack it was given, in bytes, as the ground is told.
    given: usize,
    /// The lowest address of what was filled.
    low: usize,
    /// The highest address of its stack, one past the last byte.
    top: usize,
}

/// Every thread being measured, in the order they started.
///
/// A thread takes itself out as it ends, under this lock, so that a stack
/// is never read once the thread whose stack it is has gone and it is
/// unmapped: a reader holds the lock for the whole of a read.
static WATCHED: tcsos::local::Local<Mutex<Vec<Watched>>> =
    tcsos::local::Local::new(Mutex::new(Vec::new()), || Mutex::new(Vec::new()));

/// The key the next measured thread is given.
static NEXT_KEY: AtomicU64 = AtomicU64::new(0);

/// What of the heap each node made as it was built and still holds, by the
/// role and node of the thread it runs on: see [`built`]. Filled as the
/// vehicle starts, and read, never added to, once it runs.
static BUILT: tcsos::local::Local<Mutex<Vec<(ThreadRole, NodeId, u32)>>> =
    tcsos::local::Local::new(Mutex::new(Vec::new()), || Mutex::new(Vec::new()));

/// Records what of the heap a node made as it was built, for QUERY_THREADS
/// to tell with its thread's stack.
///
/// Kept apart from the thread, which takes its place among those measured
/// only once it is running, and that may be after this is told. Called as
/// the vehicle starts, where allocating is allowed; a node built again --
/// one the ground enables after releasing it -- keeps the figure it was
/// first built with.
///
/// # Arguments
///
/// * `role`  - The role of the node's thread: a node's or a ground link's.
/// * `node`  - Its node.
/// * `bytes` - What it made and still holds.
pub fn built(role: ThreadRole, node: NodeId, bytes: usize) {
    let Ok(mut built) = BUILT.lock() else {
        return;
    };
    let bytes = u32::try_from(bytes).unwrap_or(u32::MAX);
    match built.iter_mut().find(|(r, n, _)| *r == role && *n == node) {
        Some(found) => found.2 = bytes,
        None => built.push((role, node, bytes)),
    }
}

/// Records what of the heap a device's link to the ground made as it was
/// built, which has no thread of its own and is driven from the main
/// thread's (see `runtime::fabric`'s `Worker::threaded`): added to the
/// main thread's figure, so that QUERY_THREADS still tells of every byte
/// the nodes made.
///
/// Called as the vehicle starts, where allocating is allowed, once for each
/// link: a link to the ground is opened once and never built again.
///
/// # Arguments
///
/// * `bytes` - What the link made and still holds.
pub fn built_on_main(bytes: usize) {
    let Ok(mut built) = BUILT.lock() else {
        return;
    };
    let bytes = u32::try_from(bytes).unwrap_or(u32::MAX);
    let main = (ThreadRole::Main, NO_NODE);
    match built.iter_mut().find(|(r, n, _)| (*r, *n) == main) {
        Some(found) => found.2 = found.2.saturating_add(bytes),
        None => built.push((main.0, main.1, bytes)),
    }
}

/// What [`built`] was told of a node's thread.
///
/// # Arguments
///
/// * `role` - The thread's role.
/// * `node` - Its node.
///
/// # Returns
///
/// The bytes; nought where nothing was told, as for every thread that
/// belongs to no node.
fn built_of(role: ThreadRole, node: NodeId) -> u32 {
    BUILT.lock().map_or(0, |built| {
        built
            .iter()
            .find(|(r, n, _)| *r == role && *n == node)
            .map_or(0, |found| found.2)
    })
}

/// Sets the stack each node's thread made from here on is given.
///
/// # Arguments
///
/// * `bytes` - The configuration's `thread_stack`.
pub fn set_stack(bytes: u32) {
    STACK_BYTES.store(bytes as usize, Ordering::Relaxed);
}

/// The stack each node's thread made now is given, in bytes.
///
/// # Returns
///
/// What [`set_stack`] last set, or the default.
pub fn stack() -> usize {
    STACK_BYTES.load(Ordering::Relaxed)
}

/// Makes room to measure this many more threads.
///
/// Called as a configuration is loaded, so that a thread that starts later,
/// for a node the ground starts, takes its place without allocating.
///
/// # Arguments
///
/// * `threads` - How many more threads may start.
pub fn expect(threads: usize) {
    if let Ok(mut watched) = WATCHED.lock() {
        watched.reserve(threads);
    }
}

#[cfg(test)]
thread_local! {
    /// Whether [`spawn`] refuses every thread asked of it on this thread,
    /// as the system refuses one it has no memory for: see [`refusing`].
    /// A Cell, as thread-local state no other thread can reach.
    static REFUSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with every thread it asks [`spawn`] for refused, so that a test
/// can see what is done without one. Only the calling thread's requests are
/// refused, so tests running beside it are not touched.
///
/// # Arguments
///
/// * `f` - What to run.
///
/// # Returns
///
/// What `f` returns.
#[cfg(test)]
pub fn refusing<T>(f: impl FnOnce() -> T) -> T {
    REFUSING.with(|refusing| refusing.set(true));
    let done = f();
    REFUSING.with(|refusing| refusing.set(false));
    done
}

/// Starts a thread, named `name`, with the stack its role is given, and
/// measured from its start.
///
/// # Arguments
///
/// * `role` - What the thread is for: a node's and a ground link's are
///            given [`stack`] bytes, every other [`service_stack`]'s.
/// * `node` - The node it belongs to, or [`NO_NODE`].
/// * `name` - What the thread is called in a log, a debugger and `ps -T`.
/// * `f`    - What the thread runs.
///
/// # Returns
///
/// The thread.
///
/// # Errors
///
/// Why the thread could not be started: what it would lock does not fit
/// under the limit on locked memory (see `room_to_lock`), the system
/// would not make it, or it ended before it ran `f`.
///
/// The first is checked before the thread is made because the standard
/// library's own start-up in the new thread -- the alternative stack it
/// maps there for a stack overflow's signal -- is refused by that limit
/// after the thread exists, and fails in a way that ends the whole process
/// at once, which no waiting here can catch: the child would end killed,
/// rather than saying why as [`spawn_or_end`] and a node left without its
/// thread do. The wait for the thread to run is kept for anything else
/// that ends it first.
///
/// The check counts what is locked when it is made, so nothing may be
/// locked between it and the new thread's start-up but what that start-up
/// itself takes: `spawn` returns only once the thread has started and
/// registered itself, and `f` must allocate nothing as it begins.
/// Whatever it needs -- a buffer, a packer -- its starter makes and moves
/// into it, for its starter may start another thread at once, whose
/// check would not see what `f` was still taking.
pub fn spawn<F, T>(
    role: ThreadRole,
    node: NodeId,
    name: impl Into<String>,
    f: F,
) -> std::io::Result<JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    #[cfg(test)]
    if REFUSING.with(std::cell::Cell::get) {
        return Err(std::io::Error::other("refused, as the test asked"));
    }
    let given = if role.has_node() {
        stack()
    } else {
        service_stack(role)
    };
    room_to_lock(given)?;
    // Told when the thread runs; dropped unsent where it never does.
    let (started, running) = std::sync::mpsc::sync_channel::<()>(1);
    let thread = Builder::new().name(name.into()).stack_size(given).spawn(
        move || {
            // Told only once what the thread allocates as it begins is
            // had, so that the next thread's check sees it.
            let _watched = Watch::start(role, node, given);
            #[cfg(test)]
            WATCHED_YET.with(|yet| yet.set(true));
            tell(&started);
            if role.has_node() {
                run(f)
            } else {
                run_or_end(role, f)
            }
        },
    )?;
    match running.recv() {
        Ok(()) => Ok(thread),
        Err(_) => Err(std::io::Error::other(
            "it ended before it ran: the system could not give it what a \
             thread needs as it starts",
        )),
    }
}

/// Tells [`spawn`] that the thread calling this has started.
///
/// # Arguments
///
/// * `started` - Where it is told.
fn tell(started: &std::sync::mpsc::SyncSender<()>) {
    #[cfg(test)]
    TOLD_WATCHED.with(|told| told.set(WATCHED_YET.with(Cell::get)));
    let _ = started.send(());
}

/// Whether a thread with a stack of `given` bytes fits under the limit on
/// what the process may lock, where it locks what it maps.
///
/// Reads the limit and what is locked now, and adds what the thread would
/// lock ([`tcsos::thread::locked_to_start`]). A process that has locked
/// nothing -- run without locking, or where locking was refused and it
/// runs on -- and one with no limit, are never refused here. Two threads
/// started at once from two threads could each see room for one; tcspecial
/// starts its own threads one after another, and a node's from the
/// commands thread alone, so they are not. A thread already running that
/// allocated meanwhile could take the room too, which is why [`spawn`]
/// waits for each thread's start-up and its function allocates nothing as
/// it begins.
///
/// # Arguments
///
/// * `given` - The thread's stack, in bytes.
///
/// # Errors
///
/// What it would lock, what is left, and the limit, where it does not fit.
fn room_to_lock(given: usize) -> std::io::Result<()> {
    #[cfg(test)]
    let (limit, locked) = LOCK_FIGURES
        .with(std::cell::Cell::get)
        .unwrap_or((tcsos::memory::lock_limit(), tcsos::memory::locked()));
    #[cfg(not(test))]
    let (limit, locked) =
        (tcsos::memory::lock_limit(), tcsos::memory::locked());
    let (Some(limit), Some(locked)) = (limit, locked) else {
        return Ok(());
    };
    if limit == u64::MAX || locked == 0 {
        return Ok(());
    }
    let needed = tcsos::thread::locked_to_start(given);
    let left = limit.saturating_sub(locked);
    if needed <= left {
        return Ok(());
    }
    Err(std::io::Error::other(format!(
        "it would lock {needed} bytes (its stack of {given}, and what the \
         system adds to start a thread), and only {left} of the limit of \
         {limit} on locked memory are left"
    )))
}

#[cfg(test)]
thread_local! {
    /// Whether this thread, started by [`spawn`], has registered itself.
    /// A Cell, as thread-local state no other thread can reach.
    static WATCHED_YET: Cell<bool> = const { Cell::new(false) };

    /// Whether, when [`spawn`] was told this thread had started, it had
    /// registered itself: which a test reads from the thread's own
    /// function. A Cell, as thread-local state no other thread can reach.
    static TOLD_WATCHED: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
use std::cell::Cell;

#[cfg(test)]
thread_local! {
    /// The limit on locked memory and what is locked, as [`room_to_lock`]
    /// reads them on this thread, where a test sets them: see
    /// [`locking_as`]. A Cell, as thread-local state no other thread can
    /// reach.
    static LOCK_FIGURES: std::cell::Cell<Option<(Option<u64>, Option<u64>)>> =
        const { std::cell::Cell::new(None) };
}

/// Runs `f` with [`room_to_lock`] reading the figures given rather than
/// the process's own, on the calling thread only.
///
/// # Arguments
///
/// * `limit`  - The limit on locked memory, `u64::MAX` for none.
/// * `locked` - What is locked.
/// * `f`      - What to run.
///
/// # Returns
///
/// What `f` returns.
#[cfg(test)]
fn locking_as<T>(limit: u64, locked: u64, f: impl FnOnce() -> T) -> T {
    LOCK_FIGURES.with(|figures| figures.set(Some((Some(limit), Some(locked)))));
    let done = f();
    LOCK_FIGURES.with(|figures| figures.set(None));
    done
}

/// Starts a thread as [`spawn`] does, and ends the child where it cannot:
/// a thread that tcspecial cannot have is memory that cannot be had, and
/// is met as [`crate::runtime::memory::ran_out`] meets it -- the child ends
/// at once, saying so and the limit on what it may lock, so that the
/// supervisor gives the configuration up for the one beneath, or starts it
/// again unlocked -- rather than as a panic, or a vehicle flying without
/// its beacons or its commands.
///
/// # Arguments
///
/// * `role` - What the thread is for.
/// * `node` - The node it belongs to, or [`NO_NODE`].
/// * `name` - What the thread is called in a log, a debugger and `ps -T`.
/// * `f`    - What the thread runs.
///
/// # Returns
///
/// The thread.
pub fn spawn_or_end<F, T>(
    role: ThreadRole,
    node: NodeId,
    name: impl Into<String>,
    f: F,
) -> JoinHandle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let name = name.into();
    let given = if role.has_node() {
        stack()
    } else {
        service_stack(role)
    };
    match spawn(role, node, name.as_str(), f) {
        Ok(thread) => thread,
        Err(e) => {
            log::error!("the {name} thread cannot be started: {e}");
            crate::runtime::memory::ran_out(given)
        }
    }
}

/// Runs what a service thread was started for -- the commands', the
/// beacons', the signals' or segsend's -- and ends the child if it panics.
///
/// A node's panic is caught where its operation is performed and reported
/// against it, and the pass goes on; a service thread has nothing to go on
/// without it. A vehicle that has lost its beacons cannot be heard, and one
/// that has lost its commands cannot be told to stop or restart, so it is
/// ended, as a crash is, and the supervisor starts a fresh child: one that
/// ends with [`BAD`](crate::runtime::supervisor::BAD) has its configuration
/// given up for the one beneath it. The panic's own message, with its file
/// and line, has been said already by the panic hook; this says what is
/// done about it.
///
/// The child ends at once, without what an orderly exit runs: the other
/// threads are left where they are, whatever the panic left half done.
///
/// # Arguments
///
/// * `role` - What the thread is for, for the message.
/// * `f`    - What the thread runs.
///
/// # Returns
///
/// What `f` returns, where it does not panic.
fn run_or_end<F: FnOnce() -> T, T>(role: ThreadRole, f: F) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(f))) {
        Ok(done) => done,
        Err(_) => {
            let mut said = [0u8; 256];
            let at = panicked(role, &mut said);
            tcsos::memory::say_and_end(
                &said[..at],
                crate::runtime::supervisor::BAD,
            )
        }
    }
}

/// Writes what [`run_or_end`] says of a service thread that panicked,
/// without allocating, since a panic may be memory that ran out.
///
/// # Arguments
///
/// * `role` - What the thread was for.
/// * `said` - Where it is written; what does not fit is left out.
///
/// # Returns
///
/// How many bytes of `said` it took.
fn panicked(role: ThreadRole, said: &mut [u8]) -> usize {
    use std::io::Write;
    let room = said.len();
    let mut rest = &mut said[..];
    // A message cut short by the buffer is still said, as far as it goes.
    let _ = writeln!(
        rest,
        "tcspecial: the {role} thread panicked, as said above, and the \
         vehicle cannot run without it: this child ends, so that the \
         supervisor starts another"
    );
    room - rest.len()
}

/// Runs what a thread was started for, in a frame of its own.
///
/// Never inlined, so that `f`'s variables are in frames below where
/// [`Watch::start`] filled from, and are measured as they are used, rather
/// than in the frame of the closure that called it, above the filling,
/// where all of them would be counted from the start.
///
/// # Arguments
///
/// * `f` - What the thread runs.
///
/// # Returns
///
/// What `f` returns.
#[inline(never)]
fn run<F: FnOnce() -> T, T>(f: F) -> T {
    f()
}

/// Measures the main thread from here on.
///
/// Called first thing in `main`, so that as little of its stack as can be is
/// in use already: what is in use is counted, but not how deep it went
/// before.
pub fn watch_main() {
    std::mem::forget(Watch::start(ThreadRole::Main, NO_NODE, 0));
}

/// A thread being measured, which takes itself out of [`WATCHED`] when it
/// is dropped, as its thread ends.
struct Watch {
    /// Its key in [`WATCHED`], or `None` where it could not be measured.
    key: Option<u64>,
}

impl Watch {
    /// Fills the calling thread's stack and puts it in [`WATCHED`].
    ///
    /// # Arguments
    ///
    /// * `role`  - What the thread is for.
    /// * `node`  - The node it belongs to, or [`NO_NODE`].
    /// * `given` - The stack it was given, in bytes, or 0 for the main
    ///             thread, whose is `ulimit -s`.
    ///
    /// # Returns
    ///
    /// The watch, which measures nothing where the thread's stack could not
    /// be found, so that a thread is never kept from starting by this.
    fn start(role: ThreadRole, node: NodeId, given: usize) -> Watch {
        let Some((bottom, top, limit)) = tcsos::thread::stack_bounds() else {
            return Watch { key: None };
        };
        let low = if role == ThreadRole::Main {
            bottom.max(here().saturating_sub(MAIN_FILLED))
        } else {
            bottom
        };
        fill(low);
        let key = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
        let Ok(mut watched) = WATCHED.lock() else {
            return Watch { key: None };
        };
        watched.push(Watched {
            key,
            role,
            node,
            given: if given == 0 { limit } else { given },
            low,
            top,
        });
        Watch { key: Some(key) }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let (Some(key), Ok(mut watched)) = (self.key, WATCHED.lock()) {
            watched.retain(|thread| thread.key != key);
        }
    }
}

/// An address in the calling function's frame.
///
/// # Returns
///
/// It, which is a little below the caller's own frame.
#[inline(never)]
fn here() -> usize {
    let mark = 0u8;
    std::hint::black_box(&mark) as *const u8 as usize
}

/// Fills the calling thread's stack with [`PATTERN`], from `low` up to a
/// little below this function's frame.
///
/// Downward, from the frame to `low`, so that the main thread's stack,
/// which the kernel grows as it is touched, grows a page at a time.
///
/// # Arguments
///
/// * `low` - The lowest address to fill: the bottom of a thread's stack.
#[inline(never)]
fn fill(low: usize) {
    let end = here().saturating_sub(UNFILLED) & !7;
    let mut at = end;
    let low = (low + 7) & !7;
    while at > low {
        at -= 8;
        // SAFETY: the calling thread's own stack, below every frame it has
        // and above its guard, which nothing holds a reference into. A
        // volatile write, because to the compiler it is memory no program
        // reads.
        unsafe { (at as *mut u64).write_volatile(PATTERN) };
    }
}

/// How deep a thread has been into its stack.
///
/// # Arguments
///
/// * `thread` - The thread, which is running: [`WATCHED`] is held.
///
/// # Returns
///
/// From the top of its stack to the lowest byte of the filling it has
/// overwritten, in bytes.
fn deepest(thread: &Watched) -> usize {
    let mut at = (thread.low + 7) & !7;
    // SAFETY: another thread's stack, which is mapped for as long as the
    // thread runs, and it runs until it has taken itself out of WATCHED,
    // which the caller holds. The thread may be writing where this reads;
    // a volatile read of eight aligned bytes sees either what was there or
    // what was written, and either is a fair answer to how deep it has
    // been.
    while at < thread.top
        && unsafe { (at as *const u64).read_volatile() } == PATTERN
    {
        at += 8;
    }
    thread.top - at
}

/// Tells of the measured threads, from the `first`.
///
/// Allocates nothing, so that it may be asked from the loop: what it tells
/// goes into `into`.
///
/// # Arguments
///
/// * `first` - The position, in the order they started, of the first
///             thread to tell of.
/// * `into`  - Where each is told of, from its start.
///
/// # Returns
///
/// How many threads are measured in all, and how many of `into` were
/// filled.
pub fn stacks(first: usize, into: &mut [ThreadStack]) -> (usize, usize) {
    let Ok(watched) = WATCHED.lock() else {
        return (0, 0);
    };
    let told = watched.iter().skip(first).zip(into.iter_mut());
    let mut filled = 0;
    for (thread, slot) in told {
        *slot = ThreadStack {
            role: thread.role,
            node: thread.node,
            stack: u32::try_from(thread.given).unwrap_or(u32::MAX),
            deepest: u32::try_from(deepest(thread)).unwrap_or(u32::MAX),
            built: built_of(thread.role, thread.node),
        };
        filled += 1;
    }
    (watched.len(), filled)
}

/// Has every thread allocate from the one malloc arena the main thread
/// does.
///
/// glibc gives each thread that allocates its own arena, reserving 64 MiB
/// of address space for it, up to eight times as many arenas as there are
/// processors. The space is mapped but never touched, so it costs no
/// memory, but locking the process's memory is refused when everything
/// mapped is more than `RLIMIT_MEMLOCK`, and three threads' arenas are 192
/// MiB of it, and each node another 64. tcspecial allocates while it
/// starts a configuration and not in its loop, so the threads have little
/// to contend for in one arena. Called before any thread is made, since a
/// thread is given its arena the first time it allocates.
///
/// # Panics
///
/// If glibc refuses the setting, which it does only for a parameter it
/// does not know.
pub fn one_arena() {
    assert!(tcsos::memory::one_arena(), "glibc takes M_ARENA_MAX");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Finds this test's own threads among those measured.
    ///
    /// # Arguments
    ///
    /// * `node` - The node the test's threads are given.
    ///
    /// # Returns
    ///
    /// The stack of each measured thread of that node, all read in one
    /// call: the tests run side by side, and the threads of the others may
    /// be more than one page. Read a page at a time, a thread of another test
    /// that ended between pages moved this test's own back into a page
    /// already read, and it was missed.
    fn of_role(node: NodeId) -> Vec<ThreadStack> {
        let mut into = vec![ThreadStack::default(); 64];
        loop {
            let (all, filled) = stacks(0, &mut into);
            if all <= into.len() {
                return into[..filled]
                    .iter()
                    .filter(|thread| thread.node == node)
                    .copied()
                    .collect();
            }
            // More started since the room was made: make room for them too.
            into.resize(all + 64, ThreadStack::default());
        }
    }

    /// A test's threads are found however many threads are measured, more
    /// than one page of them included.
    #[test]
    fn threads_past_the_first_page_are_found() {
        let node = NodeId(0x9a9e);
        let mut ends = Vec::new();
        let mut threads = Vec::new();
        for _ in 0..70 {
            let (end, ended) = tcsos::sync::mpsc::channel::<()>();
            ends.push(end);
            threads.push(
                spawn(ThreadRole::Beacons, node, "paged", move || {
                    ended.recv().expect("told to end");
                })
                .expect("the thread starts"),
            );
        }
        assert_eq!(of_role(node).len(), 70);
        for end in ends {
            end.send(()).expect("sent");
        }
        for thread in threads {
            thread.join().expect("it ends");
        }
    }

    /// `spawn` hears that a thread has started only once it has
    /// registered itself, which allocates: told before, it could start the
    /// next thread while this one was still taking memory, which the next
    /// one's check would not have seen.
    #[test]
    fn a_thread_is_told_started_only_once_it_has_registered() {
        let thread = spawn(ThreadRole::Signals, NO_NODE, "registered", || {
            TOLD_WATCHED.with(Cell::get)
        })
        .expect("started");
        assert!(thread.join().expect("joined"), "told before registering");
    }

    /// A thread that would lock more than is left under the limit is
    /// refused before it is made, saying the figures, and its function never
    /// runs; one that fits is made, and so is any where nothing is locked or
    /// there is no limit.
    #[test]
    fn a_thread_that_would_not_fit_under_the_lock_limit_is_never_made() {
        let need = tcsos::thread::locked_to_start(SIGNALS_STACK);
        let ran =
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let told = ran.clone();
        let refused = locking_as(1 << 30, (1 << 30) - need + 1, || {
            spawn(ThreadRole::Signals, NO_NODE, "too-big", move || {
                told.store(true, Ordering::Relaxed);
            })
        });
        let why = refused.expect_err("refused").to_string();
        assert!(why.contains("limit of 1073741824"), "{why}");
        assert!(!ran.load(Ordering::Relaxed), "and it never ran");

        for (limit, locked) in [
            (1 << 30, (1 << 30) - need),
            (u64::MAX, 1 << 40),
            (1 << 20, 0),
        ] {
            locking_as(limit, locked, || {
                spawn(ThreadRole::Signals, NO_NODE, "fits", || ())
                    .expect("it fits")
                    .join()
                    .expect("it ran");
            });
        }
    }

    /// A thread's depth is told while it runs, goes up when it goes deeper,
    /// is never less than it went, and the thread is gone from what is told
    /// once it has ended.
    #[test]
    fn a_thread_is_measured_while_it_runs() {
        use tcsos::sync::mpsc::channel;
        let node = NodeId(0x7e57);
        let (deeper, go_deeper) = channel::<()>();
        let (went, gone_deeper) = channel::<usize>();
        // Twenty kibibytes of stack, written so they are used, in a frame
        // of their own, which the thread makes only when told.
        #[inline(never)]
        fn deep() -> usize {
            let mut deep = [0u8; 20 * 1024];
            std::hint::black_box(&mut deep).fill(1);
            deep.len()
        }
        let thread = spawn(ThreadRole::Node, node, "measured", move || {
            go_deeper.recv().expect("told to go deeper");
            went.send(deep()).expect("said");
            go_deeper.recv().expect("told to end");
        })
        .expect("the thread starts");

        // Measured as it starts, which `spawn` waits for.
        let before = of_role(node);
        assert_eq!(before.len(), 1, "{before:?}");
        assert_eq!(before[0].role, ThreadRole::Node);
        assert_eq!(before[0].stack as usize, stack());
        assert!((before[0].deepest as usize) < 16 * 1024, "{before:?}");

        deeper.send(()).expect("sent");
        let used = gone_deeper.recv().expect("it went deeper");
        let after = of_role(node);
        assert!(after[0].deepest as usize >= used, "{after:?}");
        assert!(after[0].deepest > before[0].deepest, "{after:?}");

        deeper.send(()).expect("sent");
        thread.join().expect("it ends");
        assert!(of_role(node).is_empty(), "an ended thread is not told of");
    }

    /// A tcspecial thread has its role's stack, whatever a node's is.
    #[test]
    fn a_service_thread_has_the_service_stack() {
        let node = NodeId(0x5e4c);
        let (end, ended) = tcsos::sync::mpsc::channel::<()>();
        // A service thread belongs to no node, but this one is given an id
        // so that the test can find it among the others.
        let thread = spawn(ThreadRole::Beacons, node, "service", move || {
            ended.recv().expect("told to end");
        })
        .expect("the thread starts");
        // Measured as it starts, which `spawn` waits for.
        let told = of_role(node);
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].stack as usize, BEACONS_STACK, "{told:?}");
        end.send(()).expect("sent");
        thread.join().expect("it ends");
    }

    /// Set in the environment of the copy of the test below that is to
    /// panic, which ends the process it runs in.
    const PANICKING: &str = "TCS_THREAD_TEST_PANICKING";

    /// A service thread that panics ends the child with the bad status, so
    /// that the supervisor starts another, rather than leaving a vehicle
    /// running without its beacons or its commands. Before, the thread
    /// alone ended, and the vehicle ran on without it.
    ///
    /// The test runs itself again as a copy, since what it checks ends a
    /// process. The copy panics in a beacons thread and waits for it; were
    /// the thread to end alone, the copy would exit with [`LOST`].
    #[test]
    fn a_service_thread_that_panics_ends_the_child() {
        /// What the copy exits with if the panic ended only its thread.
        const LOST: i32 = 97;
        if tcsos::env::var_os(PANICKING).is_some() {
            let thread = spawn(ThreadRole::Beacons, NO_NODE, "beacons", || {
                panic!("as the test asks")
            })
            .expect("it starts");
            let _ = thread.join();
            tcsos::process::exit(LOST);
        }
        let name = concat!(
            module_path!(),
            "::a_service_thread_that_panics_ends_the_child"
        );
        let name = name.split_once("::").map(|(_, rest)| rest).unwrap_or(name);
        let ran = tcsos::process::Command::new(
            tcsos::env::current_exe().expect("this test"),
        )
        .args(["--exact", name, "--test-threads=1", "--nocapture"])
        .env(PANICKING, "1")
        .output()
        .expect("the copy runs");
        let said = String::from_utf8_lossy(&ran.stderr);
        assert_eq!(
            ran.status.code(),
            Some(crate::runtime::supervisor::BAD),
            "the copy {}: {said}",
            ran.status
        );
        assert!(
            said.contains("the beacons thread panicked"),
            "it says which: {said}"
        );
    }

    /// A node's thread that panics is not a service thread: the panic is
    /// its node's, the node is left without its thread, and the vehicle
    /// runs on, as it does where the thread could not be started.
    #[test]
    fn a_node_thread_that_panics_ends_only_itself() {
        let thread = spawn(ThreadRole::Node, NodeId(0), "node", || {
            panic!("as the test asks")
        })
        .expect("it starts");
        assert!(thread.join().is_err(), "the panic is the thread's alone");
    }
}
