//! Asking tcsload for a configuration.
//!
//! tcspecial reads no configuration file itself: tcsload, a program of its
//! own found beside tcspecial's executable, reads and checks the files and
//! answers in tcsprotocol's public form, [`tcsprotocol::loaded`], which this
//! reads. The code that reads YAML and XML is then not in tcspecial, whose
//! every byte of code is locked into RAM for as long as it runs; tcsload's
//! memory is the system's only while it runs, and is not locked. See
//! "Configurations read by tcsload" in `docs/tcspecial-design.rst`.
//!
//! Asked as a start begins, and by a RESTART just before it is taken: never
//! in a loop. Running tcsload and reading its answer allocates, as reading
//! the configuration here once did, and far less.
//!
//! Every way tcsload can fail is said in words a person standing by the
//! vehicle can act on, beginning with what was being read: tcsload not
//! there, not starting, ended by a signal -- the out-of-memory killer's
//! among them -- ending with a bad status, saying too much, or answering in
//! a form this does not read. And its answer is held to its own checksum:
//! the configuration tcspecial runs is the one whose checksum it reports.

use std::path::Path;

use tcsprotocol::config_digest::{digest_of_graph, ConfigDigest};
#[cfg(not(any(test, target_arch = "wasm32")))]
use tcsprotocol::loaded::{of_text, MOST_BYTES};
use tcsprotocol::loaded::{Loaded, Outcome, PROGRAM};

/// The most of what tcsload says on its error output that is kept, to be
/// repeated in the report of its failure.
#[cfg(not(any(test, target_arch = "wasm32")))]
const MOST_SAID: usize = 4096;

/// The stack of the thread that reads what tcsload says on its error
/// output, while this one reads its answer: it does nothing but read into
/// a buffer.
#[cfg(not(any(test, target_arch = "wasm32")))]
const SAID_STACK: usize = 32 * 1024;

/// What tcsload is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked<'a> {
    /// The configuration on tcspecial's command line.
    CommandLine {
        /// Its top file.
        path: &'a Path,
        /// Whether tcs-verify's report is wanted as well.
        verify: bool,
    },
    /// A configuration kept in the store.
    Kept {
        /// The store's directory.
        store: &'a Path,
        /// The configuration's checksum.
        digest: ConfigDigest,
    },
}

impl Asked<'_> {
    /// What was being read, as a report of a failure begins.
    ///
    /// # Returns
    ///
    /// The words.
    fn about(&self) -> String {
        match self {
            Asked::CommandLine { path, .. } => path.display().to_string(),
            Asked::Kept { store, digest } => {
                format!("configuration {digest} in {}", store.display())
            }
        }
    }
}

/// Asks tcsload for the configuration on tcspecial's command line, with the
/// run's simulator file.
///
/// # Arguments
///
/// * `path`   - The configuration.
/// * `verify` - Whether to have what tcs-verify says of it as well.
///
/// # Returns
///
/// tcsload's answer, its checksum held to what it carries.
///
/// # Errors
///
/// Why there is no answer: how tcsload failed, in words beginning with
/// `path`.
pub fn command_line(path: &Path, verify: bool) -> Result<Loaded, String> {
    ask(&Asked::CommandLine { path, verify })
}

/// Asks tcsload for the configuration a store keeps under a checksum, which
/// it computes again from the files and holds to their name.
///
/// # Arguments
///
/// * `store`  - The store's directory.
/// * `digest` - The configuration's checksum.
///
/// # Returns
///
/// tcsload's answer, its checksum held to what it carries.
///
/// # Errors
///
/// Why there is no answer: how tcsload failed.
pub fn kept(store: &Path, digest: ConfigDigest) -> Result<Loaded, String> {
    ask(&Asked::Kept { store, digest })
}

/// Asks tcsload, and holds its answer to its checksum.
///
/// # Arguments
///
/// * `asked` - What to ask.
///
/// # Returns
///
/// The answer.
///
/// # Errors
///
/// How tcsload failed, or the answer's checksum not being what it carries,
/// in words beginning with what was being read.
fn ask(asked: &Asked) -> Result<Loaded, String> {
    let about = asked.about();
    let loaded = answer(asked).map_err(|why| format!("{about}: {why}"))?;
    signed(loaded).map_err(|why| format!("{about}: {why}"))
}

/// Holds an answer to its checksum: the checksum tcsload computed from the
/// files must be the one the configuration it carries gives.
///
/// # Arguments
///
/// * `loaded` - The answer.
///
/// # Returns
///
/// The answer, unchanged.
///
/// # Errors
///
/// Where the two differ, or the carried configuration's cannot be computed.
fn signed(loaded: Loaded) -> Result<Loaded, String> {
    if let Outcome::Read(read) = &loaded.outcome {
        let carried = digest_of_graph(&read.graph).map_err(|e| {
            format!("the configuration {PROGRAM} sent has no checksum: {e}")
        })?;
        if carried != read.digest {
            return Err(format!(
                "{PROGRAM} said the configuration's checksum is {}, but what \
                 it sent has checksum {carried}: it was changed between \
                 {PROGRAM} and tcspecial, or the two are from different \
                 builds; install them together",
                read.digest
            ));
        }
    }
    Ok(loaded)
}

/// What tcsload answers, in a test and in the web page's build: tcsload's
/// own code, asked here, and its answer written and read back as the real
/// one is. A test then needs no tcsload built beside it -- the process
/// between is tested by `tests/tcsload.rs`, which runs the real one -- and
/// a web page, which can start no program and locks no memory, has no
/// reason to keep the reading out of tcspecial.
///
/// # Arguments
///
/// * `asked` - What to ask.
///
/// # Returns
///
/// The answer.
///
/// # Errors
///
/// None: the form is the one this reads.
#[cfg(any(test, target_arch = "wasm32"))]
fn answer(asked: &Asked) -> Result<Loaded, String> {
    use tcsverify::load::{load, Request};

    let request = match asked {
        Asked::CommandLine { path, verify } => Request::CommandLine {
            path: path.to_path_buf(),
            verify: *verify,
        },
        Asked::Kept { store, digest } => Request::Kept {
            store: store.to_path_buf(),
            digest: *digest,
        },
    };
    let text = tcsprotocol::loaded::to_text(&load(
        &request,
        crate::node::device::BUILT,
    ));
    tcsprotocol::loaded::of_text(text.as_bytes()).map_err(|e| e.to_string())
}

/// Runs tcsload, beside tcspecial's own executable, and reads its answer.
///
/// # Arguments
///
/// * `asked` - What to ask.
///
/// # Returns
///
/// The answer.
///
/// # Errors
///
/// How tcsload failed, in the user's terms.
#[cfg(not(any(test, target_arch = "wasm32")))]
fn answer(asked: &Asked) -> Result<Loaded, String> {
    use std::io::Read;
    use tcsos::process::{Command, Stdio};

    let program = crate::beside::program(
        PROGRAM,
        &format!(
            "install {PROGRAM} beside tcspecial, as the tcspecial package \
             does; `cargo build --workspace` builds it there"
        ),
    )?;
    let mut command = Command::new(&program);
    command.arg(format!("--types={}", crate::node::device::BUILT.join(",")));
    match asked {
        Asked::CommandLine { path, verify } => {
            if *verify {
                command.arg("--verify");
            }
            command.arg(path);
        }
        Asked::Kept { store, digest } => {
            command.arg("--kept").arg(store).arg(digest.to_string());
        }
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = tcsos::process::spawn(&mut command).map_err(|e| {
        format!(
            "{PROGRAM}, which reads configurations for tcspecial, could \
                 not be started: {e}{}",
            short_of_memory(e.raw_os_error())
        )
    })?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let (text, said) = std::thread::scope(|scope| {
        // Its error output is read beside its answer, so that neither pipe
        // fills while the other is waited on.
        let said = std::thread::Builder::new()
            .name(format!("{PROGRAM} stderr"))
            .stack_size(SAID_STACK)
            .spawn_scoped(scope, move || {
                let mut said = Vec::new();
                if let Some(err) = err {
                    let _ = err.take(MOST_SAID as u64).read_to_end(&mut said);
                }
                said
            });
        let mut text = Vec::new();
        let read = out
            .map(|out| out.take(MOST_BYTES as u64 + 1).read_to_end(&mut text));
        if text.len() > MOST_BYTES {
            // Said too much to be a configuration: stopped, so that it does
            // not wait on a pipe nobody reads.
            let _ = child.kill();
        }
        let said = said.ok().and_then(|said| said.join().ok());
        (
            read.map(|read| read.map(|_| text)),
            said.unwrap_or_default(),
        )
    });
    let status = child
        .wait()
        .map_err(|e| format!("{PROGRAM} could not be waited for: {e}"))?;
    let said = String::from_utf8_lossy(&said).trim().to_string();
    let said = if said.is_empty() {
        String::new()
    } else {
        format!("; it said: {said}")
    };
    if let Some(signal) = tcsos::process::ended_by(&status) {
        return Err(format!(
            "{PROGRAM}, which reads configurations for tcspecial, was ended \
             by signal {signal}{}{said}",
            if signal == 9 {
                ", which is what the kernel ends a process with when the \
                 system is out of memory: the vehicle may be short of the \
                 memory tcsload needs while it reads a configuration (see \
                 Managing memory in the manual)"
            } else {
                ""
            }
        ));
    }
    if !status.success() {
        return Err(format!(
            "{PROGRAM}, which reads configurations for tcspecial, failed, \
             with status {}{said}",
            status.code().unwrap_or(-1)
        ));
    }
    let text = match text {
        Some(Ok(text)) => text,
        Some(Err(e)) => {
            return Err(format!("{PROGRAM}'s answer could not be read: {e}"))
        }
        None => return Err(format!("{PROGRAM} gave no answer")),
    };
    if text.len() > MOST_BYTES {
        return Err(format!(
            "{PROGRAM}'s answer is longer than the {MOST_BYTES} bytes any \
             configuration needs, and was refused"
        ));
    }
    of_text(&text).map_err(|e| format!("{PROGRAM}'s answer is refused: {e}"))
}

/// Says, where a program could not be started for want of memory, that the
/// vehicle may be short of it.
///
/// # Arguments
///
/// * `errno` - Why it could not be started, where the system said.
///
/// # Returns
///
/// The words to add, empty where it was not for want of memory.
#[cfg(not(any(test, target_arch = "wasm32")))]
fn short_of_memory(errno: Option<i32>) -> &'static str {
    // ENOMEM and EAGAIN: no memory for the process, or no room for another.
    match errno {
        Some(12) | Some(11) => {
            ": the vehicle may be short of the memory tcsload needs while it \
             reads a configuration (see Managing memory in the manual)"
        }
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcsprotocol::loaded::{Read, FORMAT};

    /// An answer whose checksum is not the one its configuration gives is
    /// refused, saying so.
    #[test]
    fn an_answer_not_matching_its_checksum_is_refused() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/ping/ping.ytcs");
        let loaded = command_line(&path, false).expect("ping is read");
        assert!(matches!(loaded.outcome, Outcome::Read(_)));
        let Outcome::Read(read) = loaded.outcome else {
            unreachable!()
        };
        let forged = Loaded {
            format: FORMAT,
            path,
            run: None,
            verified: Vec::new(),
            outcome: Outcome::Read(Box::new(Read {
                digest: ConfigDigest([0; 16]),
                ..*read
            })),
        };
        let why = signed(forged).expect_err("refused");
        assert!(why.contains("different builds"), "{why}");
    }

    /// What the commands thread does with a RESTART -- starts a program
    /// with its output piped, reads an answer and holds it to its checksum
    /// -- fits in its stack with room to spare, for every shipped example:
    /// the stack is sized by it, see `crate::runtime::thread`.
    #[test]
    fn a_restart_fits_in_the_commands_stack() {
        use crate::runtime::thread::{spawn, stacks, COMMANDS_STACK};
        use tcsprotocol::{NodeId, ThreadRole, ThreadStack};

        let examples = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../examples");
        let mut answers = Vec::new();
        for entry in tcsos::fs::read_dir(&examples).expect("the examples") {
            let dir = entry.expect("an entry").path();
            let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let path = dir.join(format!("{name}.ytcs"));
            if let Ok(loaded) = command_line(&path, false) {
                if matches!(loaded.outcome, Outcome::Read(_)) {
                    answers.push(tcsprotocol::loaded::to_text(&loaded));
                }
            }
        }
        assert!(answers.len() > 10, "the examples are read");

        // A service thread belongs to no node, but this one is given an id
        // so that the test can find it among the others.
        let node = NodeId(0x10ad);
        let (done, finished) = tcsos::sync::mpsc::channel::<()>();
        let (end, ended) = tcsos::sync::mpsc::channel::<()>();
        let thread = spawn(ThreadRole::Commands, node, "restart", move || {
            for text in &answers {
                let out = tcsos::process::output(
                    &mut tcsos::process::Command::new("true"),
                )
                .expect("a program runs");
                assert!(out.status.success());
                let loaded = tcsprotocol::loaded::of_text(text.as_bytes())
                    .expect("read back");
                signed(loaded).expect("signed");
            }
            done.send(()).expect("said");
            ended.recv().expect("told to end");
        })
        .expect("the thread starts");
        finished.recv().expect("it finished");
        let mut into = [ThreadStack::default(); 64];
        let (_, filled) = stacks(0, &mut into);
        let deepest = into[..filled]
            .iter()
            .find(|thread| thread.node == node)
            .expect("measured")
            .deepest as usize;
        end.send(()).expect("sent");
        thread.join().expect("it ends");
        eprintln!("a RESTART went {deepest} bytes deep");
        assert!(
            deepest * 5 / 2 <= COMMANDS_STACK,
            "{deepest} bytes deep: COMMANDS_STACK, {COMMANDS_STACK}, is to \
             be two and a half times the deepest"
        );
    }
}
