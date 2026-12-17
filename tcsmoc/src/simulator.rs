//! Waiting for the simulator: how a harness learns that tcs-sim has made its
//! simulated devices before it starts tcspecial.
//!
//! The one way every harness waits -- tcs-moc, `tcs-sim --wait`, and a test --
//! so that there is one statement of what the exchange is and of what each
//! answer means. The messages are `tcsprotocol::ready`; the Python ground
//! station's library has the same function as `tcsmoc.simulator.wait`.

use tcsos::net::{SocketAddr, UdpSocket};
use tcsos::time::{Duration, Instant};

use tcsprotocol::ready::{Answer, Request, SetUpFor, State, ANSWER_BYTES};

/// What a harness that shows what tcs-sim finds as it starts gives
/// tcs-sim, as tcs-moc does: tcs-sim then says it on stderr alone, and
/// stops at once where any of it stops it, rather than showing it in a
/// window and waiting for somebody to close it. A window of tcs-sim's
/// waiting before tcs-sim answers here kept the harness waiting until its
/// time ran out, and then said again what the harness's own window says.
pub const NO_STARTUP_WINDOW: &str = "--no-startup-window";

/// How long one request is given before it is sent again. Short, because a
/// lost request costs nothing but another, and a harness waits on the whole.
pub const RESEND_EVERY: Duration = Duration::from_millis(200);

/// What waiting came to, where it was not a simulator ready for this run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotReady {
    /// Nothing answered at all: a simulator not running, or an address that
    /// is wrong.
    Silent { at: SocketAddr, waited: Duration },
    /// It answered, and was still starting when the time ran out: a
    /// simulator that has not finished.
    StillStarting { at: SocketAddr, waited: Duration },
    /// It could not make a simulated device, or one has stopped.
    Failed { at: SocketAddr, reason: String },
    /// It is set up for something else: each difference, with what each side
    /// has.
    Differs {
        at: SocketAddr,
        differences: Vec<String>,
    },
    /// The harness's own socket could not be made.
    Socket { at: SocketAddr, why: String },
}

impl std::fmt::Display for NotReady {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotReady::Silent { at, waited } => write!(
                f,
                "nothing answered at {at} in {} s: tcs-sim is not running, or \
                 tcs-sim.ready in the simulator file is not where it is",
                waited.as_secs_f32()
            ),
            NotReady::StillStarting { at, waited } => write!(
                f,
                "the simulator at {at} was still making its simulated \
                 devices after {} s: look at what tcs-sim says, or give it \
                 longer",
                waited.as_secs_f32()
            ),
            NotReady::Failed { at, reason } => {
                write!(
                    f,
                    "the simulator at {at} could not simulate a device: \
                     {reason}"
                )
            }
            NotReady::Differs { at, differences } => write!(
                f,
                "the simulator at {at} is set up for another run, and so is \
                 not used -- {}: stop it, or start this run on what it read",
                differences.join("; ")
            ),
            NotReady::Socket { at, why } => {
                write!(f, "cannot ask the simulator at {at}: {why}")
            }
        }
    }
}

/// Asks the simulator once what state it is in.
///
/// Requests go every [`RESEND_EVERY`] until one is answered or the time is
/// up; each carries its own number, and an answer to an earlier one counts,
/// since the state it gives is the state then and the next answer would say
/// the same or later.
///
/// # Arguments
///
/// * `at`       - Where the simulator answers, its `tcs-sim.ready`.
/// * `patience` - How long it is given to answer.
///
/// # Returns
///
/// What it said, or `None` where nothing answered in time.
///
/// # Errors
///
/// `NotReady::Socket` if the harness's own socket cannot be made or set
/// up.
pub fn ask(
    at: SocketAddr,
    patience: Duration,
) -> Result<Option<Answer>, NotReady> {
    let unspecified: SocketAddr = if at.is_ipv4() {
        "0.0.0.0:0".parse().expect("an address")
    } else {
        "[::]:0".parse().expect("an address")
    };
    let socket =
        UdpSocket::bind(unspecified).map_err(|e| NotReady::Socket {
            at,
            why: e.to_string(),
        })?;
    let started = Instant::now();
    let mut sequence = 0u32;
    let mut buffer = [0u8; ANSWER_BYTES];
    loop {
        let left = patience.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Ok(None);
        }
        // An address nothing is bound at is refused by the kernel on a
        // loopback send, which is the same as no answer: ask again.
        let _ = socket.send_to(&Request { sequence }.encode(), at);
        let wait = left.min(RESEND_EVERY);
        socket
            .set_read_timeout(Some(wait.max(Duration::from_millis(1))))
            .map_err(|e| NotReady::Socket {
                at,
                why: e.to_string(),
            })?;
        let until = Instant::now() + wait;
        while Instant::now() < until {
            match socket.recv_from(&mut buffer) {
                Ok((n, from)) if from == at => {
                    if let Some(answer) = Answer::decode(&buffer[..n]) {
                        if answer.sequence <= sequence {
                            return Ok(Some(answer));
                        }
                    }
                }
                // Something else, or from elsewhere: not this exchange.
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    break
                }
                // Refused, which a loopback send to a port nothing holds is
                // told at once: waited out as silence is, so that asking
                // nobody does not spin.
                Err(_) => {
                    tcsos::thread::sleep(
                        until.saturating_duration_since(Instant::now()),
                    );
                    break;
                }
            }
        }
        sequence = sequence.wrapping_add(1);
    }
}

/// Waits for the simulator to be ready for this run.
///
/// # Arguments
///
/// * `at`       - Where the simulator answers, its `tcs-sim.ready`.
/// * `ours`     - The run the simulator must be set up for.
/// * `patience` - How long to wait in all.
///
/// # Returns
///
/// `Ok` once the simulator is ready and set up for this run.
///
/// # Errors
///
/// A difference (`NotReady::Differs`) and a failure (`NotReady::Failed`)
/// are said at once, being things more waiting does not mend; silence
/// (`NotReady::Silent`) and a simulator still starting
/// (`NotReady::StillStarting`) are said when the time is up, and are told
/// apart, being different faults with different remedies.
/// `NotReady::Socket` if the harness's own socket cannot be made.
pub fn wait(
    at: SocketAddr,
    ours: &SetUpFor,
    patience: Duration,
) -> Result<(), NotReady> {
    let started = Instant::now();
    let mut heard = false;
    loop {
        let left = patience.saturating_sub(started.elapsed());
        if left.is_zero() {
            let waited = started.elapsed();
            return Err(if heard {
                NotReady::StillStarting { at, waited }
            } else {
                NotReady::Silent { at, waited }
            });
        }
        let Some(answer) = ask(at, left)? else {
            continue;
        };
        heard = true;
        let differences = ours.differences(&answer.set_up_for);
        if !differences.is_empty() {
            return Err(NotReady::Differs { at, differences });
        }
        match answer.state {
            State::Ready => return Ok(()),
            State::Failed => {
                return Err(NotReady::Failed {
                    at,
                    reason: answer.reason.as_str().to_string(),
                })
            }
            State::Starting => tcsos::thread::sleep(RESEND_EVERY.min(left)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcsos::sync::atomic::{AtomicU8, Ordering};
    use tcsos::sync::Arc;
    use tcsprotocol::config_digest::ConfigDigest;
    use tcsprotocol::ready::{Reason, Request};
    use tcsprotocol::simulate::Mode;

    /// Makes the run a test's simulator is set up for.
    ///
    /// # Arguments
    ///
    /// * `mode` - How much of the run is simulated.
    ///
    /// # Returns
    ///
    /// The run, with fixed digests that differ from each other.
    fn set_up(mode: Mode) -> SetUpFor {
        SetUpFor {
            configuration: ConfigDigest([3; 32]),
            simulator: ConfigDigest([4; 32]),
            mode,
        }
    }

    /// Starts a simulator that answers with whatever state `state` holds, as
    /// tcs-sim does, on a thread of its own.
    ///
    /// # Arguments
    ///
    /// * `mode`  - What its answers say it is set up for.
    /// * `state` - The state it answers with: 0 starting, 1 ready, 3
    ///             starting once and ready from then on, anything else
    ///             failed. Changed by the test while it runs.
    ///
    /// # Returns
    ///
    /// Where it answers.
    fn simulator(mode: Mode, state: Arc<AtomicU8>) -> SocketAddr {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let at = socket.local_addr().unwrap();
        tcsos::thread::spawn(move || {
            let mut buffer = [0u8; 64];
            let mut out = [0u8; ANSWER_BYTES];
            while let Ok((n, from)) = socket.recv_from(&mut buffer) {
                let Some(request) = Request::decode(&buffer[..n]) else {
                    continue;
                };
                let state = match state.load(Ordering::SeqCst) {
                    0 => State::Starting,
                    1 => State::Ready,
                    3 => {
                        state.store(1, Ordering::SeqCst);
                        State::Starting
                    }
                    _ => State::Failed,
                };
                Answer {
                    sequence: request.sequence,
                    state,
                    set_up_for: set_up(mode),
                    reason: Reason::of("temp_3: no pty"),
                }
                .encode(&mut out);
                let _ = socket.send_to(&out, from);
            }
        });
        at
    }

    #[test]
    fn a_ready_simulator_set_up_for_this_run_is_waited_for() {
        // Starting when first asked, as a simulator still making its
        // devices is, and ready when asked again.
        let state = Arc::new(AtomicU8::new(3));
        let at = simulator(Mode::All, state.clone());
        wait(at, &set_up(Mode::All), Duration::from_secs(5)).expect("ready");
        assert_eq!(state.load(Ordering::SeqCst), 1, "asked while starting");
    }

    #[test]
    fn a_failure_and_a_difference_are_said_at_once() {
        let at = simulator(Mode::All, Arc::new(AtomicU8::new(2)));
        let said =
            wait(at, &set_up(Mode::All), Duration::from_secs(5)).unwrap_err();
        assert_eq!(
            said,
            NotReady::Failed {
                at,
                reason: "temp_3: no pty".into()
            }
        );

        let at = simulator(Mode::Some, Arc::new(AtomicU8::new(1)));
        let said =
            wait(at, &set_up(Mode::All), Duration::from_secs(5)).unwrap_err();
        assert!(matches!(said, NotReady::Differs { .. }), "{said}");
    }

    #[test]
    fn silence_and_starting_are_told_apart() {
        let at = simulator(Mode::All, Arc::new(AtomicU8::new(0)));
        let said = wait(at, &set_up(Mode::All), Duration::from_millis(500))
            .unwrap_err();
        assert!(matches!(said, NotReady::StillStarting { .. }), "{said}");

        // A port nothing answers at.
        let nobody = UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let said = wait(nobody, &set_up(Mode::All), Duration::from_millis(500))
            .unwrap_err();
        assert!(matches!(said, NotReady::Silent { .. }), "{said}");
    }
}
