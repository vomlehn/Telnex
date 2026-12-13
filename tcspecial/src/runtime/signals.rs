//! The two signals that stop the vehicle, SIGINT and SIGTERM, taken by a
//! thread of their own rather than by a handler, in the child that runs the
//! vehicle.
//!
//! A handler runs in whichever thread the kernel picks and can only set a
//! flag. A stop that arrives between a RESTART being taken and the child's
//! exit for it must stop the vehicle rather than be turned into a restart,
//! so it has to be seen however late it comes. See "Restarting" in
//! `docs/tcspecial-design.rst`.
//!
//! So the two are blocked in every thread from the first moment of `main`,
//! before any thread is made -- the supervisor starts the child with them
//! blocked already -- and every thread inherits the block. A signal that is
//! blocked everywhere stays pending in the process until something takes
//! it. One thread, made here, sleeps until one comes, takes it and turns it
//! into a stop. A child about to exit for a restart first ends that thread
//! ([`before_exec`]) and looks at what is pending: a stop taken or pending
//! then makes the exit a good one, and the supervisor stops rather than
//! starting another. Having looked, it gives the two back their default
//! action and unblocks them, so that one arriving after the look and before
//! the exit ends the child by that signal, which the supervisor takes as a
//! stop too: nothing is left between the look and the exit for a stop to be
//! lost in. A stop sent to the supervisor itself, which is where a service
//! manager sends one, is passed on to the child and stops the supervisor
//! whatever the child exits with.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tcsos::signals::Stops;
use tcsos::thread::JoinHandle;

use log::info;

/// Whether a stop signal has been taken, by this image.
static SIGNALLED: tcsos::local::Local<AtomicBool> =
    tcsos::local::Local::new(AtomicBool::new(false), || AtomicBool::new(false));

/// Whether the vehicle's loop is there to be stopped by a signal, which
/// [`listening`] says: before it is, a stop ends the process at once, as a
/// signal nobody handles does.
static LISTENING: tcsos::local::Local<AtomicBool> =
    tcsos::local::Local::new(AtomicBool::new(false), || AtomicBool::new(false));

/// Whether [`start`] could not start the thread, and gave the two signals
/// back their default action instead, which nothing after may take away.
static GIVEN_BACK: tcsos::local::Local<AtomicBool> =
    tcsos::local::Local::new(AtomicBool::new(false), || AtomicBool::new(false));

/// The thread that takes the signals.
struct Taker {
    /// The thread, to be joined.
    thread: JoinHandle<()>,
    /// What it sleeps in, for another thread to end.
    stops: Arc<Stops>,
}

/// The thread, until [`before_exec`] ends and joins it.
static TAKER: tcsos::local::Local<Mutex<Option<Taker>>> =
    tcsos::local::Local::new(Mutex::new(None), || Mutex::new(None));

/// Blocks the two signals in this thread, and so in every thread made after,
/// and starts the thread that takes them.
///
/// The first thing `main` does after noting how it was started, before any
/// thread is made: a thread made before would not inherit the block, and a
/// signal the kernel gave it would be handled the old way, or not at all.
///
/// # Arguments
///
/// * `stop` - What a signal taken once the loop is listening calls: sets the
///            loop's stop flag.
pub fn start(stop: fn()) {
    tcsos::signals::block();
    let started = Stops::new().and_then(|stops| {
        let stops = Arc::new(stops);
        let taking = stops.clone();
        let thread = crate::runtime::thread::spawn(
            tcsprotocol::ThreadRole::Signals,
            tcsprotocol::NO_NODE,
            "signals",
            move || take(&taking, stop),
        )?;
        Ok(Taker { thread, stops })
    });
    match started {
        Ok(taker) => {
            if let Ok(mut held) = TAKER.lock() {
                *held = Some(taker);
            }
        }
        Err(e) => {
            // Nothing would take the two, blocked in every thread, and the
            // vehicle could not be stopped. Given back their default action
            // here, before any other thread is made to inherit the block, a
            // stop ends the process at once: abruptly, but it ends. The
            // ground is told by the vehicle's status.
            tcsos::signals::default_and_unblock();
            GIVEN_BACK.store(true, Ordering::SeqCst);
            crate::runtime::vehicle_status::set_signals(
                tcsprotocol::status::ErrorNumber::NoThread,
            );
            log::error!(
                "the signals thread cannot be started: {e}; SIGINT and \
                 SIGTERM end tcspecial at once rather than stopping it in \
                 order"
            );
        }
    }
}

/// Takes the two signals until the taking is ended, asleep between them.
///
/// One taken before the loop is listening ends the process at once, with
/// the status a shell gives a process a signal ended, as the signal would
/// have done unhandled: nothing is running yet that a stop has to finish.
/// One taken after asks the loop to stop.
///
/// # Arguments
///
/// * `stops` - What the signals are taken with.
/// * `stop`  - What asks the loop to stop.
fn take(stops: &Stops, stop: fn()) {
    while let Some(taken) = stops.take() {
        SIGNALLED.store(true, Ordering::SeqCst);
        if !LISTENING.load(Ordering::SeqCst) {
            tcsos::process::exit(128 + taken);
        }
        stop();
    }
}

/// Says that the vehicle's loop is there to be stopped: from now a signal
/// asks it to stop, finishing its pass, rather than ending the process.
///
/// # Returns
///
/// Whether [`start`] has settled how the signals are taken: `false` only
/// where it was never called, as in a test, for the caller to handle them
/// another way. Where it could not start the thread it is `true` all the
/// same, and the default action it gave them back stays: a handler put in
/// its place would take a stop asked for while a RESTART is ending the
/// child, and the child would exit for the restart rather than stop.
pub fn listening() -> bool {
    LISTENING.store(true, Ordering::SeqCst);
    GIVEN_BACK.load(Ordering::SeqCst)
        || TAKER.lock().map(|held| held.is_some()).unwrap_or(false)
}

/// Ends the thread that takes the signals, so that nothing takes one from
/// here to the exit, and says whether a stop has been asked for.
///
/// For a restart, just before the child exits for one: a stop asked for is
/// one the restart is turned into, since a vehicle somebody asked to stop
/// must stop. Where none has been, the two signals are given back their
/// default action and unblocked in this thread, so that one arriving from
/// here to the exit ends the process by that signal, which the supervisor
/// takes as a stop, rather than staying pending and being lost with it.
///
/// # Returns
///
/// Whether a stop signal has been taken by this image or is pending now.
pub fn before_exec() -> bool {
    let taker = TAKER.lock().ok().and_then(|mut held| held.take());
    let took = taker.is_some();
    if let Some(taker) = taker {
        taker.stops.end();
        let _ = taker.thread.join();
    }
    let asked = SIGNALLED.load(Ordering::SeqCst) || tcsos::signals::pending();
    if asked {
        info!("a stop was asked for as the restart was under way: stopping");
    } else if took {
        // Only where this process took the signals: a test that never did
        // keeps whatever its harness set.
        tcsos::signals::default_and_unblock();
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcsos::process::Command;

    /// Set in the environment of the copy of this test that is to be
    /// stopped, as the restart's child would be.
    const CHILD: &str = "TCS_SIGNALS_TEST_CHILD";

    /// What the copy exits with if a stop is lost.
    const LOST: i32 = 3;

    /// Asks a loop to stop; there is none here.
    fn nothing() {}

    /// A stop that arrives after the restart has looked, and before the
    /// child exits, ends the child by that signal rather than being lost
    /// with it.
    ///
    /// The test runs itself again as a child, since what it checks ends a
    /// process. The copy takes the signals as a vehicle does, looks as a
    /// restart does, and then is sent SIGTERM -- to its own thread, so that
    /// none of the test harness's threads, which have no block, takes it --
    /// and exits as for a restart. It must die of the SIGTERM.
    #[test]
    fn a_stop_after_the_look_is_not_lost() {
        if tcsos::env::var_os(CHILD).is_some() {
            start(nothing);
            assert!(!before_exec(), "no stop has been asked for yet");
            tcsos::signals::terminate_this_thread();
            tcsos::process::exit(LOST);
        }
        let name =
            concat!(module_path!(), "::a_stop_after_the_look_is_not_lost");
        let name = name.split_once("::").map(|(_, rest)| rest).unwrap_or(name);
        let status = tcsos::process::status(
            Command::new(tcsos::env::current_exe().expect("this test"))
                .args(["--exact", name, "--test-threads=1", "--nocapture"])
                .env(CHILD, "1"),
        )
        .expect("the copy runs");
        assert_eq!(
            tcsos::process::ended_by(&status),
            Some(tcsos::signals::TERMINATE),
            "the stop was lost: the copy {status}"
        );
    }

    /// Where the signals thread cannot be started, tcspecial runs on, says
    /// so in the vehicle's status, and a stop still ends it, at once: the
    /// two are given back their default action rather than left blocked
    /// with nothing to take them. Before, the child was ended.
    ///
    /// Run as a copy, as the test above is, since it ends a process.
    #[test]
    fn without_the_signals_thread_a_stop_still_ends_it() {
        if tcsos::env::var_os(CHILD).is_some() {
            crate::runtime::thread::refusing(|| start(nothing));
            assert_eq!(
                crate::runtime::vehicle_status::now().signals,
                tcsprotocol::status::ErrorNumber::NoThread
            );
            // And once the loop listens, which must leave the default
            // action alone rather than put a handler in its place.
            assert!(listening(), "the signals are settled");
            tcsos::signals::terminate_this_thread();
            tcsos::process::exit(LOST);
        }
        let name = concat!(
            module_path!(),
            "::without_the_signals_thread_a_stop_still_ends_it"
        );
        let name = name.split_once("::").map(|(_, rest)| rest).unwrap_or(name);
        let status = tcsos::process::status(
            Command::new(tcsos::env::current_exe().expect("this test"))
                .args(["--exact", name, "--test-threads=1", "--nocapture"])
                .env(CHILD, "1"),
        )
        .expect("the copy runs");
        assert_eq!(
            tcsos::process::ended_by(&status),
            Some(tcsos::signals::TERMINATE),
            "the copy {status}"
        );
    }
}
