//! Whether the simulator is ready: the messages a harness and tcs-sim exchange
//! on tcs-sim's readiness socket.
//!
//! A simulated device has to exist before tcspecial looks for it, so whatever
//! starts a simulated run -- the harness -- starts tcs-sim first and asks it,
//! at the UDP address its simulator file states as `tcs-sim.ready`, whether it
//! has made them. tcspecial takes no part: flight software that knows nothing
//! of a simulator cannot wait for the wrong one. See "Waiting for the
//! Simulator" in `docs/tcspecial-design.rst`.
//!
//! The exchange is a request and an answer and nothing is held between
//! exchanges: a request carries a sequence number and the answer carries it
//! back, so a harness can be stopped, started again and ask as often as it
//! likes, and a lost request is simply sent again.
//!
//! Both messages are fixed in size and read and written in fixed buffers, so
//! answering is no allocation in tcs-sim's running loop. Big-endian, as the
//! rest of the link is.

use crate::config_digest::{ConfigDigest, DIGEST_BYTES};
use crate::simulate::Mode;

/// What a request begins with: `TSRQ`.
const REQUEST_MAGIC: [u8; 4] = *b"TSRQ";
/// What an answer begins with: `TSRA`.
const ANSWER_MAGIC: [u8; 4] = *b"TSRA";

/// How long a request is: the magic and a sequence number.
pub const REQUEST_BYTES: usize = 8;

/// The most of a failure's reason an answer carries. A longer one is cut
/// short, at a character, as every other text the protocol carries is.
pub const REASON_BYTES: usize = 240;

/// How long an answer is: the magic, the sequence number, the state, the
/// mode, the two digests, the reason's length and the reason.
pub const ANSWER_BYTES: usize = REASON_AT + REASON_BYTES;

/// Where an answer's configuration digest starts: after the magic, the
/// sequence number, the state and the mode.
const CONFIGURATION_AT: usize = 4 + 4 + 1 + 1;
/// Where its simulator file's digest starts.
const SIMULATOR_AT: usize = CONFIGURATION_AT + DIGEST_BYTES;
/// Where the reason's length starts.
const REASON_LENGTH_AT: usize = SIMULATOR_AT + DIGEST_BYTES;
/// Where the reason starts.
const REASON_AT: usize = REASON_LENGTH_AT + 2;

/// A harness asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub sequence: u32,
}

impl Request {
    /// Writes the request as it is sent.
    ///
    /// # Returns
    ///
    /// The magic and the sequence number, most significant byte first.
    pub fn encode(&self) -> [u8; REQUEST_BYTES] {
        let mut out = [0u8; REQUEST_BYTES];
        out[..4].copy_from_slice(&REQUEST_MAGIC);
        out[4..].copy_from_slice(&self.sequence.to_be_bytes());
        out
    }

    /// Reads a request.
    ///
    /// # Arguments
    ///
    /// * `bytes` - The datagram received.
    ///
    /// # Returns
    ///
    /// The request, or `None` for a datagram that is not one: something else
    /// sent to the address is ignored rather than answered.
    pub fn decode(bytes: &[u8]) -> Option<Request> {
        if bytes.len() != REQUEST_BYTES || bytes[..4] != REQUEST_MAGIC {
            return None;
        }
        Some(Request {
            sequence: u32::from_be_bytes([
                bytes[4], bytes[5], bytes[6], bytes[7],
            ]),
        })
    }
}

/// The simulator's state now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Still making simulated devices.
    Starting,
    /// Every simulated device it will provide exists and answers: each link
    /// made, each socket bound or listening, each `i2c-stub` chip found and
    /// loaded. The simulated devices are there; nothing is said about any
    /// packet.
    Ready,
    /// It could not make a simulated device, or one has stopped: the reason
    /// says which device and why.
    Failed,
}

impl State {
    /// Gives the byte that says this state in an answer.
    ///
    /// # Returns
    ///
    /// 0 for starting, 1 for ready, 2 for failed.
    fn code(self) -> u8 {
        match self {
            State::Starting => 0,
            State::Ready => 1,
            State::Failed => 2,
        }
    }

    /// Reads the state an answer's byte says: [`State::code`] the other way.
    ///
    /// # Arguments
    ///
    /// * `code` - The byte.
    ///
    /// # Returns
    ///
    /// The state, or `None` for a byte that says none.
    fn of(code: u8) -> Option<State> {
        match code {
            0 => Some(State::Starting),
            1 => Some(State::Ready),
            2 => Some(State::Failed),
            _ => None,
        }
    }

    /// Names the state, for a person.
    ///
    /// # Returns
    ///
    /// `starting`, `ready` or `failed`.
    pub fn name(self) -> &'static str {
        match self {
            State::Starting => "starting",
            State::Ready => "ready",
            State::Failed => "failed",
        }
    }
}

/// Gives the byte that says a simulation mode in an answer.
///
/// # Arguments
///
/// * `mode` - The mode.
///
/// # Returns
///
/// 0 for `none`, 1 for `some`, 2 for `all`.
fn mode_code(mode: Mode) -> u8 {
    match mode {
        Mode::None => 0,
        Mode::Some => 1,
        Mode::All => 2,
    }
}

/// Reads the mode an answer's byte says: [`mode_code`] the other way.
///
/// # Arguments
///
/// * `code` - The byte.
///
/// # Returns
///
/// The mode, or `None` for a byte that says none.
fn mode_of(code: u8) -> Option<Mode> {
    match code {
        0 => Some(Mode::None),
        1 => Some(Mode::Some),
        2 => Some(Mode::All),
        _ => None,
    }
}

/// A failure's reason, held in a fixed buffer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Reason {
    bytes: [u8; REASON_BYTES],
    len: usize,
}

impl Reason {
    pub const EMPTY: Reason = Reason {
        bytes: [0; REASON_BYTES],
        len: 0,
    };

    /// Makes a reason of some text, cut short at a character where it would
    /// not fit.
    ///
    /// # Arguments
    ///
    /// * `text` - The reason.
    ///
    /// # Returns
    ///
    /// At most [`REASON_BYTES`] bytes of it.
    pub fn of(text: &str) -> Reason {
        let mut len = text.len().min(REASON_BYTES);
        while !text.is_char_boundary(len) {
            len -= 1;
        }
        let mut reason = Reason::EMPTY;
        reason.bytes[..len].copy_from_slice(&text.as_bytes()[..len]);
        reason.len = len;
        reason
    }

    pub fn as_str(&self) -> &str {
        // Only ever filled from a str, cut at a character, or checked as it
        // was decoded.
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl std::fmt::Debug for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

/// What the simulator is set up for: what a harness compares with its own
/// before it starts tcspecial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetUpFor {
    /// The digest of the tcspecial configuration it read, as
    /// `crate::config_digest::digest_of_graph` takes it.
    pub configuration: ConfigDigest,
    /// The digest of its simulator file: see
    /// `crate::config_digest::digest_of_simulator_file`.
    pub simulator: ConfigDigest,
    /// Its simulation mode.
    pub mode: Mode,
}

impl SetUpFor {
    /// Lists each way this differs from the simulator's, named with what
    /// each side has.
    ///
    /// # Arguments
    ///
    /// * `theirs` - What the simulator is set up for.
    ///
    /// # Returns
    ///
    /// A sentence for each difference: empty where the two agree.
    pub fn differences(&self, theirs: &SetUpFor) -> Vec<String> {
        let mut differ = Vec::new();
        if self.configuration != theirs.configuration {
            differ.push(format!(
                "the configuration: sha256 {} here, sha256 {} in the \
                 simulator",
                self.configuration, theirs.configuration
            ));
        }
        if self.simulator != theirs.simulator {
            differ.push(format!(
                "the simulator file: sha256 {} here, sha256 {} in the \
                 simulator",
                self.simulator, theirs.simulator
            ));
        }
        if self.mode != theirs.mode {
            differ.push(format!(
                "the mode: simulate: {} here, simulate: {} in the simulator",
                self.mode, theirs.mode
            ));
        }
        differ
    }
}

/// The simulator answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// The request's sequence number, back.
    pub sequence: u32,
    pub state: State,
    pub set_up_for: SetUpFor,
    /// Why, for `Failed`; empty otherwise.
    pub reason: Reason,
}

impl Answer {
    /// Writes the answer as it is sent.
    ///
    /// # Arguments
    ///
    /// * `out` - Where it is written, all [`ANSWER_BYTES`] of it.
    pub fn encode(&self, out: &mut [u8; ANSWER_BYTES]) {
        out.fill(0);
        out[..4].copy_from_slice(&ANSWER_MAGIC);
        out[4..8].copy_from_slice(&self.sequence.to_be_bytes());
        out[8] = self.state.code();
        out[9] = mode_code(self.set_up_for.mode);
        out[CONFIGURATION_AT..SIMULATOR_AT]
            .copy_from_slice(&self.set_up_for.configuration.0);
        out[SIMULATOR_AT..REASON_LENGTH_AT]
            .copy_from_slice(&self.set_up_for.simulator.0);
        out[REASON_LENGTH_AT..REASON_AT]
            .copy_from_slice(&(self.reason.len as u16).to_be_bytes());
        out[REASON_AT..REASON_AT + self.reason.len]
            .copy_from_slice(&self.reason.bytes[..self.reason.len]);
    }

    /// Reads an answer.
    ///
    /// # Arguments
    ///
    /// * `bytes` - The datagram received.
    ///
    /// # Returns
    ///
    /// The answer, or `None` for a datagram that is not one.
    pub fn decode(bytes: &[u8]) -> Option<Answer> {
        if bytes.len() != ANSWER_BYTES || bytes[..4] != ANSWER_MAGIC {
            return None;
        }
        let digest = |at: usize| {
            let mut digest = [0u8; DIGEST_BYTES];
            digest.copy_from_slice(&bytes[at..at + DIGEST_BYTES]);
            ConfigDigest(digest)
        };
        let len = u16::from_be_bytes([
            bytes[REASON_LENGTH_AT],
            bytes[REASON_LENGTH_AT + 1],
        ]) as usize;
        if len > REASON_BYTES {
            return None;
        }
        let text =
            std::str::from_utf8(&bytes[REASON_AT..REASON_AT + len]).ok()?;
        Some(Answer {
            sequence: u32::from_be_bytes([
                bytes[4], bytes[5], bytes[6], bytes[7],
            ]),
            state: State::of(bytes[8])?,
            set_up_for: SetUpFor {
                configuration: digest(CONFIGURATION_AT),
                simulator: digest(SIMULATOR_AT),
                mode: mode_of(bytes[9])?,
            },
            reason: Reason::of(text),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes an answer with fixed digests and sequence number.
    ///
    /// # Arguments
    ///
    /// * `state`  - The simulator's state.
    /// * `reason` - Why, for a failure.
    ///
    /// # Returns
    ///
    /// The answer.
    fn answer(state: State, reason: &str) -> Answer {
        Answer {
            sequence: 0xdead_beef,
            state,
            set_up_for: SetUpFor {
                configuration: ConfigDigest([1; DIGEST_BYTES]),
                simulator: ConfigDigest([2; DIGEST_BYTES]),
                mode: Mode::All,
            },
            reason: Reason::of(reason),
        }
    }

    #[test]
    fn a_request_and_an_answer_come_back_as_they_went() {
        let request = Request { sequence: 7 };
        assert_eq!(Request::decode(&request.encode()), Some(request));

        for (state, reason) in [
            (State::Starting, ""),
            (State::Ready, ""),
            (State::Failed, "temp_3: /dev/x is taken"),
        ] {
            let sent = answer(state, reason);
            let mut out = [0u8; ANSWER_BYTES];
            sent.encode(&mut out);
            assert_eq!(Answer::decode(&out), Some(sent));
        }
    }

    #[test]
    fn what_is_not_a_message_is_not_read_as_one() {
        assert_eq!(Request::decode(b"TSRQ"), None);
        assert_eq!(Request::decode(b"XXXX\0\0\0\x01"), None);
        let mut out = [0u8; ANSWER_BYTES];
        answer(State::Ready, "").encode(&mut out);
        out[8] = 9;
        assert_eq!(Answer::decode(&out), None, "no such state");
        assert_eq!(Answer::decode(&out[..10]), None, "too short");
    }

    /// A reason too long to carry is cut short at a character, not in one.
    #[test]
    fn a_long_reason_is_cut_at_a_character() {
        let long = "é".repeat(REASON_BYTES);
        let reason = Reason::of(&long);
        assert!(reason.as_str().len() <= REASON_BYTES);
        assert!(reason.as_str().chars().all(|c| c == 'é'));
    }

    #[test]
    fn a_difference_names_what_differs_and_what_each_side_has() {
        let ours = answer(State::Ready, "").set_up_for;
        assert!(ours.differences(&ours).is_empty());
        let theirs = SetUpFor {
            mode: Mode::Some,
            ..ours
        };
        assert_eq!(
            ours.differences(&theirs),
            ["the mode: simulate: all here, simulate: some in the simulator"]
        );
    }
}
