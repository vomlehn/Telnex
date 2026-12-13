//! Handing each filled telemetry log segment to `segsend`.
//!
//! The telemetry log is written in segment files, and a segment that has
//! filled is no longer the log's to keep: left where it is, a long flight
//! fills the directory it was given. So each one is handed, by name, to a
//! program called `segsend`, which takes it from there -- downlinks it,
//! compresses it, or, as the one shipped with tcspecial does for testing,
//! deletes it. What a mission does with its segments is the mission's
//! business, and a program of its own is where that business can be written
//! without changing the flight software.
//!
//! # Out of the log's name before it is handed over
//!
//! tcslog hands a filled segment over through `WriteCallbacks::send`, and
//! requires that when that returns there is no file of the log's naming
//! pattern left at that path. So the file is first renamed, by putting
//! [`PENDING_SUFFIX`] on the end of its name, and it is the renamed file that
//! `segsend` is given. A rename within a directory is a metadata operation,
//! cheap enough to do with the log's lock held, and it leaves the file where
//! it was if anything after it goes wrong: a segment `segsend` never got to is
//! found by its suffix at the next start and handed over then.
//!
//! # One at a time, on a thread of its own
//!
//! The log is written from the pass and from the command interpreter, and
//! neither may wait for a program to run. The callback puts the renamed name
//! on a queue of fixed size and returns; a thread started with the log takes
//! each name off it, starts `segsend` on it and waits for it to finish before
//! starting the next. One at a time because the segments are in order and a
//! downlink is one link: two `segsend`s at once would be racing for it.
//!
//! # No allocation once running
//!
//! What goes on the queue is which log's directory the segment is in and
//! the segment's own name, in a buffer of fixed size, a directory entry's
//! longest: the queue's room is made when the queue is, and a full path in
//! each of its places would be 4 KiB of locked memory each, for names
//! that are tens of bytes. Each log renames its segments in buffers of its
//! own, and the thread joins a directory and a name into one of its own
//! and starts `segsend` with `posix_spawn` from it. Nothing a segment is handed over with comes from the heap. A
//! queue that is full -- `segsend` slower than the log fills -- leaves the
//! segment renamed in the directory, said once, for the next start to send.
//!
//! # A segsend that is not there
//!
//! `segsend` is looked for at every start, whether or not the configuration
//! keeps a log, and what was found is the first thing the vehicle's status
//! answers for (`runtime::vehicle_status`), which every beacon's status flag
//! says is worth asking, and QUERY_STATUS answers. A vehicle without it runs
//! on: each filled segment is renamed out of the log as ever, and left in
//! its directory for the next start that has `segsend`, as a segment the
//! queue had no room for is. Each time `segsend` is run says again what
//! became of it, so a `segsend` that goes missing, or is put back, while the
//! vehicle runs is told of too.

use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tcsos::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};

use log::{error, info};
use tcsprotocol::status::ErrorNumber;

use crate::runtime::vehicle_status;

/// What the program a filled segment is handed to is called.
pub const SEGSEND: &str = "segsend";

/// What a segment's name has put on its end once it has left the log, and
/// before `segsend` has dealt with it.
///
/// Anything that does not end with the log's own suffix would take the file
/// out of the log's naming pattern; this one says why it was taken out.
pub const PENDING_SUFFIX: &str = ".segsend";

/// The longest name a segment can have in its directory, with the pending
/// suffix and the terminating nul: the kernel's own limit on a name.
const NAME_BYTES: usize = tcsos::fs::NAME_BYTES;

/// How many segments can be waiting for `segsend` at once.
///
/// A segment is filled in the time it takes to write its size in bytes,
/// which is minutes at the rates a vehicle sends at, so a queue this deep
/// rides out a `segsend` that takes many segments' time to deal with one,
/// and the segments every log finds in its directory as it opens. Its room,
/// a name's length a segment, is made once, at the start.
const WAITING: usize = 64;

/// A segment waiting for `segsend`: which log directory it is in, and its
/// name there, nul-terminated, in a buffer that does not move.
struct Name {
    /// The directory, by its place in [`SegSend`]'s table of them.
    dir: usize,
    /// The segment's name in it.
    bytes: [u8; NAME_BYTES],
}

impl Name {
    /// Makes the name of a segment in a directory, with `suffix` put on its
    /// end.
    ///
    /// # Arguments
    ///
    /// * `dir`    - The directory, by its place in the table.
    /// * `file`   - The segment's name in it.
    /// * `suffix` - What to put on its end; empty for the name as it is.
    ///
    /// # Returns
    ///
    /// The name, nul-terminated, or `None` where it is longer than a name
    /// may be or has a nul in it.
    fn of(dir: usize, file: &[u8], suffix: &str) -> Option<Name> {
        let suffix = suffix.as_bytes();
        let length = file.len() + suffix.len();
        if length >= NAME_BYTES || file.contains(&0) || suffix.contains(&0) {
            return None;
        }
        let mut bytes = [0u8; NAME_BYTES];
        bytes[..file.len()].copy_from_slice(file);
        bytes[file.len()..length].copy_from_slice(suffix);
        Some(Name { dir, bytes })
    }

    /// The name, without its nul.
    fn file(&self) -> &[u8] {
        // Made only by `of`, which leaves a nul after the name and none in it.
        let end = self.bytes.iter().position(|&b| b == 0).unwrap_or(0);
        &self.bytes[..end]
    }
}

/// Room for one path, made once, that a path is joined in from its parts
/// and handed to the system nul-terminated, so that nothing is allocated
/// however long it is.
struct Joined {
    /// The path and its nul, in room for the longest there may be.
    bytes: Vec<u8>,
}

impl Joined {
    /// Makes the room.
    ///
    /// For startup: it allocates.
    ///
    /// # Returns
    ///
    /// Room for the longest path.
    fn new() -> Joined {
        Joined {
            bytes: Vec::with_capacity(tcsos::fs::PATH_BYTES),
        }
    }

    /// Joins parts into a path, in the room made for it.
    ///
    /// # Arguments
    ///
    /// * `parts` - The bytes of the path, one part after another.
    ///
    /// # Returns
    ///
    /// The path, nul-terminated, or `None` where it is longer than a path
    /// may be or has a nul in it.
    fn of(&mut self, parts: &[&[u8]]) -> Option<&CStr> {
        let length: usize = parts.iter().map(|part| part.len()).sum();
        if length >= tcsos::fs::PATH_BYTES
            || parts.iter().any(|part| part.contains(&0))
        {
            return None;
        }
        // Within the capacity made at the start, so never grown.
        self.bytes.clear();
        for part in parts {
            self.bytes.extend_from_slice(part);
        }
        self.bytes.push(0);
        CStr::from_bytes_with_nul(&self.bytes).ok()
    }
}

/// Each log directory segments are handed over from, in the order the logs
/// were opened: what a [`Name`]'s `dir` is the place of.
///
/// Made as the logs are opened, at the start, and only read after.
#[derive(Default)]
struct Dirs {
    /// Each directory, as the first log kept in it named it, and as it is
    /// known whatever it is called: its canonical path.
    each: Vec<(PathBuf, PathBuf)>,
}

/// The thread that runs `segsend`, and the queue every log hands its filled
/// segments to it by.
///
/// One for the whole vehicle, however many logs it keeps: the segments of
/// all of them go down one link, so they are handed over one at a time and in
/// the order they filled. Cloning yields another handle on the same queue.
#[derive(Clone)]
pub struct SegSend {
    /// `None` where nothing was started: see [`SegSend::none`] and
    /// [`SegSend::left`].
    queue: Option<SyncSender<Name>>,
    /// Whether a filled segment is renamed out of the log: always, but for
    /// [`SegSend::none`].
    renames: bool,
    /// The log directories, each looked through once for segments a
    /// previous run left pending, so that two logs kept in one directory do
    /// not hand the same segment over twice.
    dirs: Arc<Mutex<Dirs>>,
}

impl SegSend {
    /// Starts the thread that hands segments to `program`.
    ///
    /// For startup: it allocates.
    ///
    /// # Arguments
    ///
    /// * `program` - The `segsend` to run on each filled segment.
    ///
    /// # Returns
    ///
    /// A handle on the queue the thread takes segments from.
    ///
    /// # Errors
    ///
    /// What is wrong, as the vehicle's status numbers it and in words:
    /// [`ErrorNumber::NotStarted`] where `program`'s name has a nul in it,
    /// [`ErrorNumber::NoThread`] where the thread that runs it cannot be
    /// started.
    pub fn start(program: &Path) -> Result<SegSend, (ErrorNumber, String)> {
        let program_c = CString::new(program.as_os_str().as_encoded_bytes())
            .map_err(|_| {
                (
                    ErrorNumber::NotStarted,
                    format!("{} has a nul in its name", program.display()),
                )
            })?;
        let (queue, waiting) = sync_channel::<Name>(WAITING);
        let shown = program.display().to_string();
        let dirs = Arc::new(Mutex::new(Dirs::default()));
        let theirs = dirs.clone();
        // Made here rather than in the thread: see
        // [`crate::runtime::thread::spawn`].
        let joined = Joined::new();
        crate::runtime::thread::spawn(
            tcsprotocol::ThreadRole::Segsend,
            tcsprotocol::NO_NODE,
            SEGSEND,
            move || send_each(&program_c, &shown, &theirs, waiting, joined),
        )
        .map_err(|e| {
            (
                ErrorNumber::NoThread,
                format!(
                    "the thread that runs {SEGSEND} cannot be started: {e}"
                ),
            )
        })?;
        Ok(SegSend {
            queue: Some(queue),
            renames: true,
            dirs,
        })
    }

    /// Makes a handle for a vehicle that keeps a log and has no `segsend`
    /// it can run: each filled segment is renamed out of the log, as ever,
    /// and left in its directory, said once a log, for the next start that
    /// has `segsend` to hand over.
    ///
    /// # Returns
    ///
    /// The handle, with no queue.
    pub fn left() -> SegSend {
        SegSend {
            queue: None,
            renames: true,
            dirs: Arc::new(Mutex::new(Dirs::default())),
        }
    }

    /// Makes a handle that starts nothing and leaves filled segments where
    /// they are.
    ///
    /// For a vehicle that keeps no log -- no `log.directory` and no `log`
    /// node -- which has nothing to hand over; and for the tests, which fill
    /// no segments.
    ///
    /// # Returns
    ///
    /// The handle, with no queue.
    pub fn none() -> SegSend {
        SegSend {
            queue: None,
            renames: false,
            dirs: Arc::new(Mutex::new(Dirs::default())),
        }
    }

    /// Makes what a log kept in `dir` is opened with, having first handed
    /// over every segment a previous run left pending there.
    ///
    /// For startup, before the log is opened: it reads the directory, and
    /// opening the log hands over the segments it finds, which should go
    /// after the ones renamed before them.
    ///
    /// A directory already swept, by another log kept in it, is not swept
    /// again. A pending segment whose name is too long is said and left.
    ///
    /// # Arguments
    ///
    /// * `dir` - The directory the log is kept in.
    ///
    /// # Returns
    ///
    /// The log's end of the queue, which hands over nothing where this
    /// handle was made by [`SegSend::none`].
    ///
    /// # Errors
    ///
    /// What is wrong, said in words, where `dir` cannot be read or the
    /// thread that runs `segsend` has stopped.
    pub fn handoff(&self, dir: &Path) -> Result<Handoff, String> {
        let mut place = 0;
        if let Some(queue) = &self.queue {
            let key = tcsos::fs::canonicalize(dir)
                .unwrap_or_else(|_| dir.to_path_buf());
            let mut dirs = self.dirs.lock().expect("nothing panics holding it");
            match dirs.each.iter().position(|(_, known)| *known == key) {
                Some(at) => place = at,
                None => {
                    place = dirs.each.len();
                    dirs.each.push((dir.to_path_buf(), key));
                    for pending in left_pending(dir)? {
                        let file = pending
                            .file_name()
                            .map_or(&[][..], |name| name.as_encoded_bytes());
                        let Some(name) = Name::of(place, file, "") else {
                            error!(
                                "{}: too long a name to hand to {SEGSEND}; \
                                 left where it is",
                                pending.display()
                            );
                            continue;
                        };
                        // Waited on where the queue is full, there being no
                        // loop yet to hold up.
                        if queue.send(name).is_err() {
                            return Err(format!(
                                "the thread that runs {SEGSEND} has stopped"
                            ));
                        }
                    }
                }
            }
        }
        Ok(Handoff {
            queue: self.queue.clone(),
            renames: self.renames,
            overflowing: false,
            dir: dir.to_path_buf(),
            place,
            from: Joined::new(),
            to: Joined::new(),
        })
    }
}

/// Where one log hands its filled segments over: its end of the queue.
///
/// What a log is opened with, as its `WriteCallbacks`.
pub struct Handoff {
    /// The queue, or `None` where nothing was started.
    queue: Option<SyncSender<Name>>,
    /// Whether a filled segment is renamed out of the log: see
    /// [`SegSend::renames`].
    renames: bool,
    /// Whether the last segment found the queue full, or no queue, so that
    /// a run of them is said once rather than once a segment.
    overflowing: bool,
    /// The log's directory, which every segment it hands over is in.
    dir: PathBuf,
    /// The directory's place in the table the thread joins names to.
    place: usize,
    /// Where a segment's path is made to rename it from.
    from: Joined,
    /// Where its new path is made.
    to: Joined,
}

impl tcslog::WriteCallbacks for Handoff {
    /// Rename the filled segment out of the log's naming pattern and queue it
    /// for `segsend`.
    ///
    /// An error only where the file could not be renamed, which is the one
    /// case in which the log's bound on its directory has stopped holding.
    fn send(&mut self, path: &Path) -> std::io::Result<()> {
        if !self.renames {
            // Nothing to hand it to: see `SegSend::none`.
            return Ok(());
        }
        let invalid = |why: &str| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, why)
        };
        if path.parent() != Some(self.dir.as_path()) {
            return Err(invalid(
                "a segment handed over is not in its log's directory",
            ));
        }
        let file = path
            .file_name()
            .map_or(&[][..], |name| name.as_encoded_bytes());
        let path = path.as_os_str().as_encoded_bytes();
        let suffix = PENDING_SUFFIX.as_bytes();
        let (Some(from), Some(to), Some(queued)) = (
            self.from.of(&[path]),
            self.to.of(&[path, suffix]),
            Name::of(self.place, file, PENDING_SUFFIX),
        ) else {
            return Err(invalid("a segment's name is too long to rename"));
        };
        tcsos::fs::rename_c(from, to)?;

        let Some(queue) = &self.queue else {
            // No segsend to hand it to: see `SegSend::left`.
            if !self.overflowing {
                error!(
                    "{} and the segments that fill after it are left in the \
                     log directory, there being no {SEGSEND} this start can \
                     run; the next start that has one hands them over",
                    String::from_utf8_lossy(queued.file()),
                );
            }
            self.overflowing = true;
            return Ok(());
        };
        match queue.try_send(queued) {
            Ok(()) => {
                if self.overflowing {
                    info!("{SEGSEND} is keeping up again");
                }
                self.overflowing = false;
            }
            Err(TrySendError::Full(to)) => {
                if !self.overflowing {
                    error!(
                        "{} is waiting for {SEGSEND}, which has {WAITING} \
                         segments still to deal with; it and any others like \
                         it are left in the log directory and handed over at \
                         the next start",
                        String::from_utf8_lossy(to.file()),
                    );
                }
                self.overflowing = true;
            }
            Err(TrySendError::Disconnected(to)) => {
                vehicle_status::set_segsend(ErrorNumber::Stopped);
                error!(
                    "{} is left in the log directory: the thread that runs \
                     {SEGSEND} has stopped",
                    String::from_utf8_lossy(to.file()),
                );
            }
        }
        Ok(())
    }
}

/// Finds the segments a previous run renamed and did not hand over.
///
/// # Arguments
///
/// * `dir` - The log directory to look in.
///
/// # Returns
///
/// The paths of the files in `dir` whose names end in [`PENDING_SUFFIX`],
/// oldest first. Oldest by name, which is how tcslog names segments: by the
/// time each was begun.
///
/// # Errors
///
/// What is wrong, naming `dir`, where it cannot be read.
fn left_pending(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = tcsos::fs::read_dir(dir).map_err(|e| {
        format!("the telemetry log directory, {}: {e}", dir.display())
    })?;
    let mut pending: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                name.as_encoded_bytes().ends_with(PENDING_SUFFIX.as_bytes())
            })
        })
        .collect();
    pending.sort();
    Ok(pending)
}

/// Hands each name that arrives to `program`, one at a time, until the queue
/// is closed.
///
/// A `program` that cannot be run, or ends with a status other than 0, is
/// reported and the next name handed over.
///
/// # Arguments
///
/// * `program` - The `segsend` to run.
/// * `shown`   - Its path, for saying what went wrong with it.
/// * `dirs`    - The log directories, which each name is in one of.
/// * `waiting` - The queue the names arrive on.
/// * `joined`  - Where each name's path is joined.
fn send_each(
    program: &CStr,
    shown: &str,
    dirs: &Mutex<Dirs>,
    waiting: Receiver<Name>,
    mut joined: Joined,
) {
    while let Ok(name) = waiting.recv() {
        let path = {
            let dirs = dirs.lock().unwrap_or_else(|e| e.into_inner());
            let dir = dirs
                .each
                .get(name.dir)
                .map_or(&[][..], |(dir, _)| dir.as_os_str().as_encoded_bytes());
            joined.of(&[dir, b"/", name.file()])
        };
        let Some(path) = path else {
            error!(
                "{}: too long a path to hand to {SEGSEND}; left where it is",
                String::from_utf8_lossy(name.file())
            );
            continue;
        };
        // Each run says again what became of segsend, so that one that has
        // gone, or come back, since the start is told of.
        match tcsos::child::run(program, path) {
            Ok(status) => {
                vehicle_status::set_segsend(ErrorNumber::NoError);
                if status != 0 {
                    error!(
                        "{shown} {} ended with status {status}; what it did \
                         with the segment is its own to say",
                        path.to_string_lossy()
                    );
                }
            }
            Err(e) => {
                vehicle_status::set_segsend(match e.kind() {
                    std::io::ErrorKind::NotFound => ErrorNumber::NotFound,
                    std::io::ErrorKind::PermissionDenied => {
                        ErrorNumber::NotExecutable
                    }
                    _ => ErrorNumber::NotStarted,
                });
                error!(
                    "{shown} {} could not be run: {e}; the segment is left \
                     in the log directory for the next start",
                    path.to_string_lossy()
                );
            }
        }
    }
}

/// Finds `segsend`: beside tcspecial's own executable, where a build puts
/// both and where tcs-moc finds tcspecial.
///
/// Looked for at every start, so that a vehicle without it says so at once,
/// in its log, its startup summary and every beacon, rather than filling its
/// log directory without a word from its first full segment on; and runs
/// on without it.
///
/// # Returns
///
/// The path of `segsend`.
///
/// # Errors
///
/// What is wrong, said in the user's terms, where this program's own path
/// cannot be found or `segsend` is not a program this process may run, and
/// whether it is there.
pub fn beside_this_program() -> Result<PathBuf, crate::beside::Unusable> {
    crate::beside::program(SEGSEND, &fix())
}

/// The error number the vehicle's status gives a `segsend` that cannot be
/// run.
///
/// # Arguments
///
/// * `unusable` - Why it cannot.
///
/// # Returns
///
/// [`ErrorNumber::NotExecutable`] where it is there, and
/// [`ErrorNumber::NotFound`] where it is not.
pub fn error_number(unusable: &crate::beside::Unusable) -> ErrorNumber {
    if unusable.there {
        ErrorNumber::NotExecutable
    } else {
        ErrorNumber::NotFound
    }
}

/// How to put right a `segsend` that is not there or cannot be run.
///
/// # Returns
///
/// The words, in the user's terms.
fn fix() -> String {
    format!(
        "put the program that takes filled telemetry log segments there, \
         named {SEGSEND} (`cargo build --workspace` builds the one that \
         deletes them); until it is, the vehicle runs without it, and each \
         filled segment is left in its log directory, its name ending \
         {PENDING_SUFFIX}, for the next start that has it"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcslog::WriteCallbacks;
    use tcsos::time::Duration;

    /// A simulated `segsend` that records each name it is given, in a file
    /// beside it, and deletes the segment as the shipped one does.
    ///
    /// Run once with no name before it is returned, which it ignores, so
    /// that it is known to run: see `crate::when_not_busy`.
    ///
    /// # Arguments
    ///
    /// * `dir` - Where to put it, and the file of names it records.
    ///
    /// # Returns
    ///
    /// The simulated program's path.
    ///
    /// # Panics
    ///
    /// If it cannot be written, made executable or run.
    fn recording(dir: &Path) -> PathBuf {
        let program = dir.join("segsend");
        let record = dir.join("handed");
        tcsos::fs::write(
            &program,
            format!(
                "#!/bin/sh\n[ -n \"$1\" ] || exit 0\necho \"$1\" >> '{}'\nrm \
                 -f \"$1\"\n",
                record.display()
            ),
        )
        .expect("written");
        tcsos::fs::set_mode(&program, 0o755).expect("made executable");
        crate::when_not_busy(|| {
            tcsos::process::status(&mut tcsos::process::Command::new(&program))
                .map_err(|e| e.to_string())
        })
        .expect("the simulated segsend runs");
        program
    }

    /// Reads what the simulated segsend made by `recording` has been handed.
    ///
    /// # Arguments
    ///
    /// * `dir` - The directory the simulated segsend is in.
    ///
    /// # Returns
    ///
    /// The names it was given, in order; none where it has been given none.
    fn handed(dir: &Path) -> Vec<String> {
        tcsos::fs::read_to_string(dir.join("handed"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// Waits, for up to ten seconds, for something about the files in two
    /// directories to come true, asking again each time one of them
    /// changes.
    ///
    /// # Arguments
    ///
    /// * `dirs` - The directories whose files it is about.
    /// * `what` - Whether it has come true.
    ///
    /// # Returns
    ///
    /// Whether it came true in time.
    fn until(dirs: [&Path; 2], what: impl Fn() -> bool) -> bool {
        tcsos::fs::DirWatch::new(&dirs, tcsos::fs::Changes::Contents)
            .expect("the directories watched")
            .until(Duration::from_secs(10), || what().then_some(()))
            .expect("it waits")
            .is_some()
    }

    /// Where the thread that runs `segsend` cannot be started, starting is
    /// refused with the number the vehicle's status gives it, so that the
    /// vehicle runs on without it and says why. Before, the child was ended.
    #[test]
    fn a_thread_it_cannot_have_is_no_thread() {
        let tools = tempfile::tempdir().expect("a directory");
        let program = recording(tools.path());
        let (number, why) =
            crate::runtime::thread::refusing(|| SegSend::start(&program))
                .err()
                .expect("refused");
        assert_eq!(number, ErrorNumber::NoThread);
        assert!(why.contains("cannot be started"), "{why}");
    }

    /// A filled segment leaves the log's name at once, and `segsend` is given
    /// its new name and deals with it.
    #[test]
    fn a_filled_segment_is_renamed_and_handed_to_segsend() {
        let tools = tempfile::tempdir().expect("a directory");
        let logs = tempfile::tempdir().expect("a directory");
        let program = recording(tools.path());
        let mut handoff = SegSend::start(&program)
            .map_err(|(_, why)| why)
            .and_then(|segsend| segsend.handoff(logs.path()))
            .expect("started");

        let segment = logs.path().join("telem-1.tcslog");
        tcsos::fs::write(&segment, b"filled").expect("written");
        handoff.send(&segment).expect("handed over");
        assert!(
            !tcsos::fs::path_exists(&segment),
            "the segment is still in the log's name"
        );

        let pending = format!("{}{PENDING_SUFFIX}", segment.display());
        assert!(
            until([tools.path(), logs.path()], || {
                handed(tools.path()) == [pending.clone()]
            }),
            "{SEGSEND} was given {:?}",
            handed(tools.path())
        );
        assert!(
            until([tools.path(), logs.path()], || {
                !tcsos::fs::path_exists(Path::new(&pending))
            }),
            "{pending} was not deleted"
        );
    }

    /// What a previous run renamed and did not hand over is handed over at
    /// the next start, oldest first.
    #[test]
    fn segments_left_pending_are_handed_over_at_the_start() {
        let tools = tempfile::tempdir().expect("a directory");
        let logs = tempfile::tempdir().expect("a directory");
        let program = recording(tools.path());
        let older = logs.path().join(format!("telem-1.tcslog{PENDING_SUFFIX}"));
        let newer = logs.path().join(format!("telem-2.tcslog{PENDING_SUFFIX}"));
        tcsos::fs::write(&newer, b"").expect("written");
        tcsos::fs::write(&older, b"").expect("written");
        tcsos::fs::write(logs.path().join("telem-3.tcslog"), b"")
            .expect("written");

        let segsend = SegSend::start(&program).expect("started");
        let _handoff = segsend.handoff(logs.path()).expect("swept");
        // A second log in the same directory hands nothing over again.
        let _another = segsend.handoff(logs.path()).expect("not swept twice");
        let want = [older.display().to_string(), newer.display().to_string()];
        assert!(
            until([tools.path(), logs.path()], || handed(tools.path()) == want),
            "{SEGSEND} was given {:?}",
            handed(tools.path())
        );
    }

    /// segsend is started with no signal blocked, though the thread that
    /// starts it has the stop signals blocked, as every thread of
    /// tcspecial's has. The program run is a script that says, by its exit
    /// status, whether it found any blocked: run through `env`, which leaves
    /// the mask as it finds it, where a shell would clear it.
    #[test]
    fn segsend_starts_with_no_signal_blocked() {
        let dir = tempfile::tempdir().expect("a directory");
        let script = dir.path().join("mask");
        tcsos::fs::write(
            &script,
            "#!/usr/bin/env python3\n\
             import sys\n\
             for line in open('/proc/self/status'):\n\
             \x20   if line.startswith('SigBlk:'):\n\
             \x20       sys.exit(0 if int(line.split()[1], 16) == 0 else 1)\n\
             sys.exit(2)\n",
        )
        .expect("written");
        tcsos::fs::set_mode(&script, 0o755).expect("made executable");
        let mut room = Joined::new();
        let name = room
            .of(&[script.as_os_str().as_encoded_bytes()])
            .expect("a name");

        let ended = tcsos::signals::with_stops_blocked(|| {
            tcsos::child::run(c"/usr/bin/env", name)
        });
        assert_eq!(ended.expect("it runs"), 0, "it found a signal blocked");
    }

    /// The queue's room is a directory entry's name a segment, not a
    /// path's: it is made at the start and locked, and paths would make it
    /// 256 KiB.
    #[test]
    fn the_queue_holds_names_not_paths() {
        assert!(
            std::mem::size_of::<Name>() * WAITING <= 20 * 1024,
            "{} bytes",
            std::mem::size_of::<Name>() * WAITING
        );
    }

    /// A segment that is not in its log's directory is refused, not handed
    /// over to be looked for in the wrong one.
    #[test]
    fn a_segment_elsewhere_is_refused() {
        let tools = tempfile::tempdir().expect("a directory");
        let logs = tempfile::tempdir().expect("a directory");
        let program = recording(tools.path());
        let mut handoff = SegSend::start(&program)
            .map_err(|(_, why)| why)
            .and_then(|segsend| segsend.handoff(logs.path()))
            .expect("started");
        let elsewhere = tools.path().join("telem-1.tcslog");
        tcsos::fs::write(&elsewhere, b"filled").expect("written");
        assert!(handoff.send(&elsewhere).is_err());
        assert!(tcsos::fs::path_exists(&elsewhere), "it was moved");
    }

    /// A `segsend` that is not there, or cannot be run, is refused by name.
    #[test]
    fn a_segsend_that_cannot_be_run_is_told_of_by_name() {
        let tools = tempfile::tempdir().expect("a directory");
        let missing = tools.path().join("segsend");
        let said = crate::beside::usable(&missing, &fix())
            .expect_err("nothing is there");
        assert!(said.why.contains(&missing.display().to_string()), "{said}");
        assert!(said.why.contains(PENDING_SUFFIX), "{said}");
        assert_eq!(error_number(&said), ErrorNumber::NotFound);

        tcsos::fs::write(&missing, b"#!/bin/sh\n").expect("written");
        tcsos::fs::set_mode(&missing, 0o644).expect("made unexecutable");
        let said = crate::beside::usable(&missing, &fix())
            .expect_err("it cannot be run");
        assert!(said.why.contains("executable"), "{said}");
        assert_eq!(error_number(&said), ErrorNumber::NotExecutable);
    }
}
