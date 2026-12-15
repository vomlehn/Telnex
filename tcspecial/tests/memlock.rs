//! The memory lock, as tcspecial meets it: a lock the limit refuses is said,
//! and run without, on a desk as in flight, and `--no-memlock` asks for
//! none.
//!
//! Each run is given a limit on locked memory of 1 MiB, far less than
//! tcspecial maps, so that the lock fails here whatever limit the machine
//! running the tests has. A lock that succeeds is not tested here: it takes
//! a limit larger than this desk's.

use tcsos::process::Command;

mod common;
use common::{bound, free, port};

/// The limit on locked memory each run is given, in bytes.
const LIMIT: u64 = 1024 * 1024;

/// Writes a configuration with no nodes into `dir`.
///
/// # Arguments
///
/// * `dir` - Where it goes, with its state file.
///
/// # Returns
///
/// Its path, and the socket its beacons are sent to, bound, so that a test
/// can hear them.
///
/// # Panics
///
/// If it cannot be written.
fn configuration(
    dir: &std::path::Path,
) -> (std::path::PathBuf, std::net::UdpSocket) {
    let beacons = bound();
    let at = || format!("127.0.0.1:{}", free());
    let path = dir.join("vehicle.ytcs");
    let state = dir.join("tcspecial.state").display().to_string();
    tcsos::fs::write(
        &path,
        format!(
            "tcspecial:
  gateway: radio
  interface: \"{}\"
  beacon: {{ default_interval: \"100 ms\", reset_interval: \"100 ms\", \
  recv: \"127.0.0.1:{}\", send: \"{}\" }}
  device_command: {{ dest_base: \"{}\", source_base: \"{}\" }}
  device_telemetry: {{ dest_base: \"{}\", source_base: \"{}\" }}
  state_file: \"{state}\"
  max_consolidator_inputs: \"32\"
  tcs_cmd: {{ recv: \"{}\", send: \"{}\" }}
",
            tcsprotocol::InterfaceDigest::of_this_build(),
            port(&beacons),
            at(),
            at(),
            at(),
            at(),
            at(),
            at(),
            at(),
        ),
    )
    .expect("written");
    (path, beacons)
}

/// The fixture simulator file that states only a mode.
///
/// # Arguments
///
/// * `mode` - The mode: `none`, `some` or `all`.
///
/// # Returns
///
/// Its path.
fn sim(mode: &str) -> String {
    format!(
        "{}/tests/simulate/{mode}-sim.yaml",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// Runs tcspecial with a limit on locked memory of [`LIMIT`] until it
/// takes commands, when it is stopped, or ends by itself.
///
/// Whether it runs on is told by the line that says it takes commands,
/// which it prints once everything has started: rather than by its being
/// alive after some time, which waits longer than it needs and on a
/// loaded machine can be too short.
///
/// # Arguments
///
/// * `mode` - The simulation mode its simulator file states; `None` for
///            no simulator file.
/// * `args` - Its arguments, before the configuration.
///
/// # Returns
///
/// Whether it ended by itself before taking commands, its status, and
/// everything it said.
///
/// # Panics
///
/// If it cannot be started.
fn run(mode: Option<&str>, args: &[&str]) -> (bool, Option<i32>, String) {
    let dir = tempfile::tempdir().expect("a directory");
    let (path, _beacons) = configuration(dir.path());
    let mut command = Command::new(env!("CARGO_BIN_EXE_tcspecial"));
    command
        .args(common::as_built())
        .args(args)
        .arg(&path)
        .env_remove("RUST_LOG")
        .env_remove("DEVICE_SIM_YAML");
    if let Some(mode) = mode {
        command.env("DEVICE_SIM_YAML", sim(mode));
    }
    tcsos::process::limit_locked_memory(&mut command, LIMIT);
    let (decisive, status, said) =
        watch(command, None, |line| line.starts_with("commands: "));
    (decisive.is_none(), status, said)
}

/// Runs a tcspecial until it says a line `decisive` picks out, when it is
/// stopped, or until it ends by itself, whichever is first.
///
/// What it says, on both outputs, comes through one pipe, whose end is
/// seen once it and every child it starts have ended: so nothing waits by
/// the clock, and nothing it said is lost.
///
/// # Arguments
///
/// * `command`  - The command, its outputs not yet set.
/// * `beacons`  - Where its beacons arrive, where the first ends the run
///                too; `None` for a run ended by a line alone.
/// * `decisive` - Whether a line it says ends the run.
///
/// # Returns
///
/// The decisive line, or `None` where it ended first; its status, where
/// it has one; and everything it said.
///
/// # Panics
///
/// If it cannot be started, or what it says cannot be read.
fn watch(
    mut command: Command,
    beacons: Option<std::net::UdpSocket>,
    decisive: impl Fn(&str) -> bool,
) -> (Option<String>, Option<i32>, String) {
    use std::io::{BufRead, Read};
    let (reader, writer) = std::io::pipe().expect("a pipe");
    command
        .stdout(writer.try_clone().expect("the pipe again"))
        .stderr(writer);
    let mut child = command.spawn().expect("tcspecial starts");
    // Its ends of the pipe went with the command, so the reader sees the end
    // of what it says when it, and every child it starts, has ended.
    drop(command);
    // The first datagram to the beacons' socket stops it: a beacon, which
    // says its beacons thread runs, or the one sent below once the run has
    // ended otherwise, which ends this thread. A stop to a run that has
    // ended already reaches a process not yet waited for, and does nothing.
    let pid = child.id();
    let hearing = beacons.map(|socket| {
        let at = socket.local_addr().expect("where the beacons go");
        // Blocks until something arrives, as the datagram below makes sure
        // something does.
        socket.set_read_timeout(None).expect("no timeout");
        let heard = tcsos::thread::spawn(move || {
            let mut datagram = [0u8; 512];
            if socket.recv(&mut datagram).is_ok() {
                let _ = tcsos::process::terminate(pid);
            }
        });
        (at, heard)
    });
    let mut lines = std::io::BufReader::new(reader);
    let mut said = String::new();
    let mut found = None;
    loop {
        let mut line = String::new();
        if lines.read_line(&mut line).expect("it can be read") == 0 {
            break;
        }
        said.push_str(&line);
        if decisive(&line) {
            found = Some(line);
            break;
        }
    }
    if found.is_some() {
        // A child this test started.
        let _ = tcsos::process::terminate(child.id());
    }
    if let Some((at, heard)) = hearing {
        let waker = std::net::UdpSocket::bind("127.0.0.1:0").expect("bound");
        waker.send_to(b"done", at).expect("the hearer woken");
        heard.join().expect("the hearer ends");
    }
    let status = child.wait().expect("it ends").code();
    let _ = lines.read_to_string(&mut said);
    (found, status, said)
}

/// A lock the limit refuses is said, with the limit and what to change for
/// this build, and the vehicle runs unlocked: in flight, and on a desk too, where it
/// once stopped. Every beacon says so, in its memory flag.
#[test]
fn a_refused_lock_is_run_without() {
    for mode in [None, Some("all")] {
        let (by_itself, _, said) = run(mode, &[]);
        assert!(!by_itself, "{mode:?}: it runs on: {said}");
        assert!(said.contains("memory: not locked: "), "{mode:?}: {said}");
        assert!(said.contains("cannot be locked"), "{mode:?}: {said}");
        assert!(said.contains("1024 KiB"), "{mode:?}: the limit: {said}");
        assert!(said.contains("--no-memlock"), "{mode:?}: {said}");
        // A debug build, as this test's tcspecial is unless the tests are
        // built for release, is told to be a release build instead.
        let advice = if cfg!(debug_assertions) {
            "cargo build --release"
        } else {
            "LimitMEMLOCK"
        };
        assert!(said.contains(advice), "{mode:?}: {said}");
    }
}

/// `--no-memlock` asks for no lock, under any mode, and the summary says
/// so.
#[test]
fn no_memlock_asks_for_none() {
    for mode in ["all", "none"] {
        let (by_itself, _, said) = run(Some(mode), &["--no-memlock"]);
        assert!(!by_itself, "{mode}: it runs on: {said}");
        assert!(
            said.contains("memory: not locked, as --no-memlock asks"),
            "{mode}: {said}"
        );
        assert!(!said.contains("cannot be locked"), "{mode}: {said}");
    }
}

/// A beacons or commands thread tcspecial cannot have once its memory is
/// locked ends the child as any memory that cannot be had does, since a
/// vehicle without either cannot be reached: said, with the limit on what it
/// may lock (the supervisor then starts it again unlocked; this test stops
/// it as soon as it takes commands, which may be first). Before, the
/// beacons thread panicked in tcspecial's main thread, and the commands
/// thread died in the standard library's start-up, leaving a vehicle that
/// took no commands and said nothing.
///
/// The limit is stepped from just above what tcspecial maps as it locks,
/// so that some step falls short at each thread in turn. The configuration
/// has no nodes and no logs, so those two are the only threads it starts
/// under the lock; one any other thing cannot have leaves the vehicle
/// running without it, as `runtime::system`, `runtime::signals` and
/// `segsend` test.
#[test]
fn a_beacons_or_commands_thread_it_cannot_have_ends_the_child() {
    // What it maps as it locks, from the refusal at the 1 MiB limit.
    let (_, _, said) = run(None, &[]);
    let mapped: u64 = said
        .split("it has ")
        .nth(1)
        .and_then(|rest| rest.split(" KiB mapped").next())
        .and_then(|kib| kib.parse().ok())
        .unwrap_or_else(|| panic!("what it maps: {said}"));

    // How many steps a thread failed at: none would mean the limits missed
    // every thread, and the test below checked nothing.
    let mut failed = 0;
    for step in 0..24u64 {
        let limit = (mapped + 32 * step) * 1024;
        let said = until_running(limit);
        for line in said.lines() {
            assert!(
                !line.contains("panicked at tcspecial/"),
                "limit {limit}: tcspecial panicked: {said}"
            );
            assert!(
                !line.contains(RESTARTED),
                "limit {limit}: the child failed some other way than for \
                 want of memory, and was to be started again: {said}"
            );
        }
        // The standard library may panic in a thread it cannot start; what
        // matters is that tcspecial then says why and ends the child.
        if said.contains("panicked") || said.contains("cannot be started") {
            failed += 1;
            assert!(
                said.contains("memory ran out")
                    && said.contains("the most it may lock is"),
                "limit {limit}: a thread failed and nothing ended: {said}"
            );
        }
    }
    assert!(
        failed > 0,
        "no limit from {mapped} KiB up made a thread fail, so nothing was \
         tested: start the steps nearer what tcspecial maps"
    );
}

/// What the supervisor says when a child that failed is to be started again
/// after a pause: killed by the standard library's abort, say, as one whose
/// thread cannot map what it needs to start is. One that ran short is
/// started again unlocked instead, which is not this.
const RESTARTED: &str = "starting it again in ";

/// Runs tcspecial with a limit on locked memory until its first beacon
/// arrives, it runs out of memory, panics in its own code or ends, and then
/// stops it.
///
/// Not until it says it takes commands: the commands thread starts before
/// the beacons thread, so a stop then could end the vehicle between the
/// beacons thread's being refused and its saying so, and the refusal would
/// look like one nothing ended. A beacon arrives only once the beacons
/// thread runs.
///
/// # Arguments
///
/// * `limit` - The limit on locked memory, in bytes.
///
/// # Returns
///
/// Everything it said, on both outputs.
///
/// # Panics
///
/// If it cannot be started.
fn until_running(limit: u64) -> String {
    let dir = tempfile::tempdir().expect("a directory");
    let (path, beacons) = configuration(dir.path());
    let mut command = Command::new(env!("CARGO_BIN_EXE_tcspecial"));
    command
        .args(common::as_built())
        .arg(&path)
        .env_remove("RUST_LOG")
        // The flight setting, under which a child that runs short is
        // started again unlocked; a desk run stops instead.
        .env("DEVICE_SIM_YAML", sim("none"));
    tcsos::process::limit_locked_memory(&mut command, limit);
    // Running, or ended for want of memory, or panicked in its own code,
    // or failed some other way -- killed by the standard library's abort,
    // say -- which the supervisor starts again after a pause that doubles,
    // so that the output never ends.
    let (_, _, said) = watch(command, Some(beacons), |line| {
        line.contains("memory ran out")
            || line.contains("panicked at tcspecial/")
            || line.contains(RESTARTED)
    });
    said
}
