//! What the tests of TCSpecial's crates share: ports for the programs they
//! start to bind, and the C library a C or C++ program they build links
//! with (see [`tcsmoc_c_library`]).
//!
//! A test that starts tcspecial, or a ground station, writes a
//! configuration naming the ports it is to bind, and finds ports nothing
//! holds by binding port 0 and taking the one the kernel chose. The socket
//! is then let go, the port being for the program, and so it is free again:
//! the next port asked for can be the same one. A test that asks for a dozen
//! named two sockets one port about once in five hundred runs, and the
//! configuration was refused, or the second program could not bind. So
//! [`free`] remembers every port it has given in this process and never
//! gives one twice, and [`bound`] never gives a socket on one of them, so
//! that a socket a test holds does not take a port another test has been
//! given for its program.
//!
//! Within a process, that is, which is where the tests of a crate run, all
//! at once. A port the kernel chose for port 0 was also one any socket on
//! the machine bound to port 0 could be given, between [`free`] giving it
//! and the program it was for binding it -- a program the test itself had
//! started, the tests' own sockets, anything -- and then the program could
//! not bind it and the test failed, now and then, under load. So [`free`]
//! gives ports from below the kernel's ephemeral range instead, which the
//! kernel never gives for port 0: only a program asking for that very
//! number can take one, and each process starts looking at a place of its
//! own, so that two test processes at once seldom meet.
//!
//! Seldom is not never: two test processes at once -- two test binaries,
//! two worktrees' tests, a test run many times over in parallel -- could
//! each give one port before either program bound it, and one program then
//! could not bind it. So a port is reserved across processes too, before it
//! is given: a lock on the byte at the port's number in one file every test
//! process on the machine opens ([`PORTS_FILE`], in `$XDG_RUNTIME_DIR` or
//! else the system's temporary directory), held until the process ends,
//! when the kernel lets it go however the process ended. A port another
//! process holds the lock on is passed over, as one this process has given
//! is.
//!
//! A dev-dependency only: it is a verification tool, and nothing that flies
//! is built from it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use tcsos::fs::{File, OpenOptions, Taken};
use tcsos::net::UdpSocket;
use tcsos::time::{Duration, Instant};

mod c_library;

pub use c_library::tcsmoc_c_library;

/// Every port [`free`] has given in this process.
static GIVEN: Mutex<BTreeSet<u16>> = Mutex::new(BTreeSet::new());

/// The file whose bytes are locked to reserve ports across processes, in
/// `$XDG_RUNTIME_DIR` or else the system's temporary directory.
const PORTS_FILE: &str = "tcs-testing-ports";

/// The open of [`PORTS_FILE`] this process holds its locks through, opened
/// once and kept open, since closing it would let every lock go; or why it
/// cannot be.
static PORTS: OnceLock<Result<File, String>> = OnceLock::new();

/// The open of [`PORTS_FILE`] this process reserves ports through.
///
/// # Returns
///
/// The file.
///
/// # Panics
///
/// If it cannot be opened, saying where it was looked for and why.
fn ports() -> &'static File {
    let opened = PORTS.get_or_init(|| {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|dir| tcsos::fs::is_dir(dir))
            .unwrap_or_else(std::env::temp_dir);
        let path = dir.join(PORTS_FILE);
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| {
                format!(
                    "{}, the file test processes reserve ports in, cannot \
                     be opened: {e}; make the directory writable, or set \
                     XDG_RUNTIME_DIR to one that is",
                    path.display()
                )
            })
    });
    match opened {
        Ok(file) => file,
        Err(why) => panic!("{why}"),
    }
}

/// The ports given so far: a test that panicked while holding them left them
/// as they were, which is still right.
///
/// # Returns
///
/// The set, locked.
fn given() -> MutexGuard<'static, BTreeSet<u16>> {
    GIVEN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The port a socket is bound to.
///
/// # Arguments
///
/// * `socket` - The socket.
///
/// # Returns
///
/// Its port.
///
/// # Panics
///
/// If the socket cannot say its address.
pub fn port(socket: &UdpSocket) -> u16 {
    socket.local_addr().expect("its address").port()
}

/// A UDP socket of a test's own on the loopback address, on a port nothing
/// holds and [`free`] has not given.
///
/// A port the kernel offers that [`free`] has given is held until one it
/// has not is found, so that it is not offered again meanwhile, and then let
/// go.
///
/// # Returns
///
/// The socket.
///
/// # Panics
///
/// If no port can be bound.
pub fn bound() -> UdpSocket {
    let mut passed_over = Vec::new();
    loop {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("a port of its own");
        if !given().contains(&port(&socket)) {
            return socket;
        }
        passed_over.push(socket);
    }
}

/// A port nothing holds and no test in this process has been given, for a
/// program a test starts to bind, from below the kernel's ephemeral range,
/// so that no socket bound to port 0 can be given it before the program
/// binds it. Given once, never again in this process, and reserved against
/// every other test process until this one ends.
///
/// # Returns
///
/// The port.
///
/// # Panics
///
/// If no port can be bound, or ports cannot be reserved.
pub fn free() -> u16 {
    free_from(ports())
}

/// A port as [`free`] gives one, reserved through `ports`.
///
/// # Arguments
///
/// * `ports` - The open of the file ports are reserved in.
///
/// # Returns
///
/// The port.
///
/// # Panics
///
/// If no port can be bound, or the file cannot be locked.
fn free_from(ports: &File) -> u16 {
    let (low, high) = unchosen();
    let span = u32::from(high - low);
    // A place of this process's own to start from, so that test processes
    // running at once do not all try the same ports first.
    let start = std::process::id().wrapping_mul(7919) % span;
    let mut given = given();
    // Ports a base is counted up from -- a gateway's ground_base plus each
    // node id -- must not reach another port given, so the first choice is
    // a port at least SPACED from every one given; only when none is left
    // is a port nearer one taken.
    for spaced in [true, false] {
        // Once no spaced port is left, none will be: say so once, and look
        // no more.
        if spaced && SPACING_SPENT.load(Ordering::Relaxed) {
            continue;
        }
        for step in 0..span {
            // A stride prime to the span visits every port once, in an
            // order that spreads them, as the kernel's choices were spread.
            let port = low + ((start + step * STRIDE) % span) as u16;
            // A port given within SPACED of this one, found in the ordered
            // set without walking all of it.
            let near = given
                .range(
                    port.saturating_sub(SPACED - 1)
                        ..=port.saturating_add(SPACED - 1),
                )
                .next()
                .is_some();
            if given.contains(&port) || (spaced && near) {
                continue;
            }
            // Reserved before it is tried, so that no other test process
            // can give it once it is found free; a port this process
            // reserved and found held is kept, and never tried again.
            match tcsos::fs::lock_one_byte(ports, port) {
                Taken::Yes => {}
                Taken::Elsewhere => continue,
                Taken::Cannot(e) => panic!(
                    "ports cannot be reserved by locking {PORTS_FILE}: {e}; \
                     set XDG_RUNTIME_DIR to a directory on a file system \
                     with locks"
                ),
            }
            given.insert(port);
            if UdpSocket::bind(("127.0.0.1", port)).is_ok() {
                return port;
            }
        }
        if spaced {
            SPACING_SPENT.store(true, Ordering::Relaxed);
        }
    }
    panic!("no port from {low} to {high} is free to give")
}

/// Whether every port [`free`] could give spaced has been given, so that it
/// looks for none again.
static SPACING_SPENT: AtomicBool = AtomicBool::new(false);

/// How far apart [`free`] keeps the ports it gives, while it can: more than
/// a configuration counts up from a base.
const SPACED: u16 = 64;

/// The step [`free`] walks the ports with: prime, and so prime to any span
/// it does not divide.
const STRIDE: u32 = 7919;

/// The ports the kernel never chooses for a socket bound to port 0: those
/// below its ephemeral range, from 10000 up, or from 1024 where the range
/// starts lower.
///
/// # Returns
///
/// The first and one past the last, `10000` and `32768` where the range
/// cannot be read.
fn unchosen() -> (u16, u16) {
    let range =
        tcsos::fs::read_to_string("/proc/sys/net/ipv4/ip_local_port_range")
            .ok()
            .and_then(|said| {
                said.split_whitespace().next()?.parse::<u16>().ok()
            });
    let high = range.unwrap_or(32768);
    let low = if high > 11024 { 10000 } else { 1024 };
    (low, high.max(low + 1))
}

/// The setting that names the kinds of kernel dummy device a run of the
/// dummy-device tests leaves out: a comma-separated list, such as `iio`,
/// which `make kernel-dummies-test LEFT_OUT=iio` sets.
pub const DUMMIES_LEFT_OUT: &str = "TCS_DUMMIES_LEFT_OUT";

/// Meets a kernel dummy device a test needs and does not find: a kind the
/// run leaves out (see [`DUMMIES_LEFT_OUT`]) is said to be, and the test is
/// to pass having tested nothing; any other fails the test, so that a run
/// never passes having tested nothing unasked.
///
/// # Arguments
///
/// * `kind` - The kind of device, as [`DUMMIES_LEFT_OUT`] names it: `can`,
///            `gpio`, `i2c`, `iio`, `phc`, `tun`, `uinput`,
///            `usb`, `v4l2`.
/// * `why`  - Why it is not there, and what makes it.
///
/// # Panics
///
/// Unless the run leaves `kind` out.
pub fn dummy_missing(kind: &str, why: &str) {
    let left_out = std::env::var(DUMMIES_LEFT_OUT).unwrap_or_default();
    if left_out.split(',').any(|named| named.trim() == kind) {
        eprintln!("left out, as {DUMMIES_LEFT_OUT} asks: {why}");
        return;
    }
    panic!(
        "{why}; or, where this kernel cannot make a {kind} dummy device, \
         leave it out with {DUMMIES_LEFT_OUT}={kind} (make \
         kernel-dummies-test LEFT_OUT={kind})"
    );
}

/// Finds the tcs-helpers checkout, for a test that reads one of its files:
/// the one `TCS_HELPERS` names, as the Makefile's own `TCS_HELPERS` does, or
/// else the one beside this tree, by beside.mk's rule -- beside the main
/// checkout, which git names, so that a worktree finds the same one.
///
/// # Returns
///
/// The checkout's directory.
///
/// # Panics
///
/// Where there is no checkout there, saying where it looked and what to do.
pub fn tcs_helpers() -> PathBuf {
    let dir = match std::env::var_os("TCS_HELPERS") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            let common = std::process::Command::new("git")
                .arg("-C")
                .arg(&tree)
                .args(["rev-parse", "--path-format=absolute"])
                .arg("--git-common-dir")
                .output()
                .ok()
                .filter(|out| out.status.success())
                .map(|out| {
                    PathBuf::from(String::from_utf8_lossy(&out.stdout).trim())
                });
            match common {
                Some(git) => git.join("../../tcs-helpers"),
                None => tree.join("../tcs-helpers"),
            }
        }
    };
    if !tcsos::fs::is_dir(dir.join("bin")) {
        panic!(
            "no tcs-helpers checkout at {}: clone \
             https://github.com/vomlehn/tcs-helpers beside this repository, \
             or set TCS_HELPERS to where it is",
            dir.display()
        );
    }
    dir
}

/// Tries `take` until it gives something, sleeping between tries until
/// one of `sources` is readable: what a test reading non-blocking
/// descriptors does in place of looking every few milliseconds.
///
/// A try that finds the source readable and still gives nothing -- a
/// datagram the reader drops, part of a frame -- is followed by another
/// wait, since that read took what was there.
///
/// # Arguments
///
/// * `sources`  - What `take` reads, as a wait waits on it: no more than
///                four, and `Source::NONE` for none.
/// * `patience` - How long to wait in all.
/// * `what`     - What is waited for, as a failure says it.
/// * `take`     - One try: what it got, or `None` for nothing yet.
///
/// # Returns
///
/// What `take` gave.
///
/// # Panics
///
/// If nothing comes within `patience`, or the wait fails.
pub fn read_soon<T>(
    sources: &[tcsos::wait::Source],
    patience: Duration,
    what: &str,
    mut take: impl FnMut() -> Option<T>,
) -> T {
    let until = Instant::now() + patience;
    loop {
        if let Some(got) = take() {
            return got;
        }
        let left = until.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "{what} did not arrive within {patience:?}");
        let mut set = [tcsos::wait::Watch::new(
            tcsos::wait::Source::NONE,
            tcsos::wait::Ready::READ,
        ); 4];
        for (watch, source) in set.iter_mut().zip(sources) {
            *watch = tcsos::wait::Watch::new(*source, tcsos::wait::Ready::READ);
        }
        match tcsos::wait::wait(&mut set[..sources.len()], Some(left)) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => panic!("the wait for {what} failed: {e}"),
        }
    }
}

/// Sleeps until `source` is readable.
///
/// # Arguments
///
/// * `source`   - What to wait on.
/// * `patience` - How long at most.
/// * `what`     - What is waited for, as a failure says it.
///
/// # Panics
///
/// If it is not readable within `patience`, or the wait fails.
pub fn readable(source: tcsos::wait::Source, patience: Duration, what: &str) {
    let mut set = [tcsos::wait::Watch::new(source, tcsos::wait::Ready::READ)];
    let ready = tcsos::wait::wait(&mut set, Some(patience))
        .unwrap_or_else(|e| panic!("the wait for {what} failed: {e}"));
    assert_eq!(ready, 1, "{what} did not arrive within {patience:?}");
}

/// Reads until `want` bytes have come, however many reads they come in,
/// sleeping on `source` while nothing is there: see [`read_soon`].
///
/// # Arguments
///
/// * `source`   - What `read` reads, as a wait waits on it.
/// * `patience` - How long to wait for each part.
/// * `what`     - What is waited for, as a failure says it.
/// * `want`     - How many bytes.
/// * `read`     - One read into the buffer given: how many bytes it put
///                there, nought or an error being nothing yet.
///
/// # Returns
///
/// The bytes, `want` of them or more where the last read gave more.
///
/// # Panics
///
/// If a part does not come within `patience`.
pub fn gather<E>(
    source: tcsos::wait::Source,
    patience: Duration,
    what: &str,
    want: usize,
    mut read: impl FnMut(&mut [u8]) -> Result<usize, E>,
) -> Vec<u8> {
    let mut buffer = [0u8; 256];
    let mut got = Vec::new();
    while got.len() < want {
        let n =
            read_soon(&[source], patience, what, || match read(&mut buffer) {
                Ok(n) if n > 0 => Some(n),
                _ => None,
            });
        got.extend_from_slice(&buffer[..n]);
    }
    got
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No port is given twice, however many are asked for: far more than a
    /// test asks for, and enough that letting each go would have repeated
    /// one many times over.
    #[test]
    fn no_port_is_given_twice() {
        let ports: Vec<u16> = (0..3000).map(|_| free()).collect();
        let distinct: BTreeSet<u16> = ports.iter().copied().collect();
        assert_eq!(distinct.len(), ports.len());
    }

    /// A port another test process holds is never given: here another
    /// open of a file of the test's own, which holds every port but one in
    /// a hundred, as a process would through its own open.
    #[test]
    fn a_port_another_process_holds_is_not_given() {
        let dir = std::env::temp_dir()
            .join(format!("tcs-testing-{}-elsewhere", std::process::id()));
        let _ = tcsos::fs::create_dir_all(&dir);
        let path = dir.join(PORTS_FILE);
        let open = || {
            OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
                .expect("opened")
        };
        let (mine, theirs) = (open(), open());
        let (low, high) = unchosen();
        for port in (low..high).filter(|port| port % 100 != 0) {
            assert!(matches!(
                tcsos::fs::lock_one_byte(&theirs, port),
                Taken::Yes
            ));
        }
        for _ in 0..20 {
            let port = free_from(&mine);
            assert_eq!(port % 100, 0, "{port} is held elsewhere");
        }
        let _ = tcsos::fs::remove_dir_all(&dir);
    }

    /// A socket of a test's own is never on a port given for a program.
    #[test]
    fn a_socket_is_not_on_a_port_given() {
        let ports: BTreeSet<u16> = (0..500).map(|_| free()).collect();
        let held: Vec<UdpSocket> = (0..2000).map(|_| bound()).collect();
        assert!(held.iter().all(|socket| !ports.contains(&port(socket))));
    }
}
