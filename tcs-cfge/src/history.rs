//! Where the undo history is kept, and how long it lives.
//!
//! The editor writes the configuration after every edit, so the history is not
//! protecting anybody's work: the work is on the disk already. What it buys is
//! the ability to undo past a restart or a crash -- a convenience and not a
//! safety net, which is what decides everything below.
//!
//! # Where
//!
//! In the user's state directory: `$XDG_STATE_HOME/tcs-cfge`, or
//! `~/.local/state/tcs-cfge` where that is not set. The specification names
//! this exact case -- "state that should persist between restarts but is not
//! important enough for data", with history and layout given as the examples
//! -- and it is not the cache directory, because a cache is something a
//! program can regenerate and this is not.
//!
//! It used to sit beside the configuration, as `<name>.tcs-gui-history`, on
//! the argument that a configuration copied to another machine should take its
//! history with it. That argument was worth less than it cost. The
//! configuration lives in a directory under version control, so the file
//! turned up in `git status`, in review and in release tarballs -- and nobody
//! has ever wanted to undo an edit on a machine they copied a file to.
//!
//! The name is the configuration's stem and a digest of its absolute path:
//! `graph-3f91c2d4e5f60718.yaml`. The stem so that a person looking in the
//! directory can tell what belongs to what, the digest so that two
//! configurations called `graph.ytcs` in two directories are two histories.
//!
//! The digest is FNV-1a, written out here, and the reason is stability: a
//! history is found again by recomputing its name, so the function must give
//! the same answer in a year. `DefaultHasher` does not promise that across
//! Rust releases, and a hash that changes with the toolchain would orphan
//! every history on the disk without saying so.
//!
//! # What it holds
//!
//! The journal -- every edit, and where the window stood in them -- and what
//! the files on the disk hold of it ([`OnDisk`]): how far into the journal
//! they go, and a digest of each as the editor last wrote it. Written after
//! every edit, whether or not the files are -- Autosave off, or a write that
//! failed -- so that the next session can put back what they lack, and can
//! tell a file something else has changed since, onto which nothing is put
//! back and from which nothing is undone. See `Editor::recover`.
//!
//! # How long
//!
//! Deleted on a clean exit, which is what every other editor does: the history
//! of a session that ended tidily is of no further use, and a directory that
//! only ever grows is a directory somebody has to tidy.
//!
//! Kept when the editor does *not* exit tidily, which is the whole point. A
//! history on the disk at startup means the last session ended badly, and the
//! undo it offers is the one somebody will want.
//!
//! And pruned at startup, two ways: a history older than a week, and one whose
//! configuration is no longer there. The first is the ordinary bound -- a
//! crash a fortnight ago is not an undo anybody is waiting for -- and the
//! second is tidiness that nothing else would do, a configuration being free
//! to be deleted or renamed by anything at all.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::journal::Journal;

/// How long a history outlives the session that wrote it.
///
/// A week. The question it answers is "did something go wrong recently enough
/// that the undo is still wanted", and a week is generous for that: nobody
/// comes back to a fortnight-old crash meaning to press undo. What it buys by
/// being generous is that somebody who crashed on Friday still has their
/// history on Monday.
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// A history as it is written down: whose it is, and what it holds.
///
/// The configuration's path is in the file because the name is a digest and a
/// digest cannot be read backwards. Two things need it: the prune, which asks
/// whether the configuration is still there, and a person looking at the
/// directory wondering what a file is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Kept {
    /// The configuration this is the history of, absolute.
    pub configuration: PathBuf,
    pub journal: Journal,
    /// What the files on the disk hold of it: see [`OnDisk`]. A history
    /// written before there was this says nothing, and is read as one that
    /// cannot be held to the files.
    #[serde(default, skip_serializing_if = "OnDisk::says_nothing")]
    pub on_disk: OnDisk,
}

/// What the files on the disk hold of a history, as the editor last wrote
/// them.
///
/// What crash recovery is judged by. The files hold the edits before
/// `saved`; those after it, up to the journal's cursor, were made and not
/// written -- autosave off, or a write that failed -- and the next session
/// puts them back. And the files must be as the editor left them, which each
/// one's digest says: a file changed since by anything else is one the
/// history no longer describes, and putting edits back onto it, or undoing
/// them, would be acting on a document nobody drew.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnDisk {
    /// How far into the journal the files reflect: the cursor as it was when
    /// they were last written.
    pub saved: usize,
    /// Each file the configuration is written as, with a SHA-256 digest of
    /// what it held when last written or read, in hexadecimal; none for a
    /// file that was not there.
    pub files: Vec<(PathBuf, Option<String>)>,
}

impl OnDisk {
    /// Says whether this holds the history to no file at all: what a
    /// history written before there was this reads as, and what is then
    /// written back as it was.
    ///
    /// # Returns
    ///
    /// True where it names no file and stands at the start.
    pub fn says_nothing(&self) -> bool {
        self.saved == 0 && self.files.is_empty()
    }

    /// Digests each of these files as it is on the disk now.
    ///
    /// # Arguments
    ///
    /// * `paths` - The files.
    ///
    /// # Returns
    ///
    /// Each, with its digest, or none where it cannot be read.
    pub fn digests_of(paths: &[PathBuf]) -> Vec<(PathBuf, Option<String>)> {
        paths
            .iter()
            .map(|path| {
                let digest =
                    std::fs::read(path).ok().map(|bytes| digest_of(&bytes));
                (path.clone(), digest)
            })
            .collect()
    }
}

/// A SHA-256 digest of what a file holds, as [`OnDisk`] keeps it: the
/// digest tcsprotocol takes every digest with.
///
/// # Arguments
///
/// * `bytes` - What the file holds.
///
/// # Returns
///
/// The digest, in lower-case hexadecimal.
pub fn digest_of(bytes: &[u8]) -> String {
    tcsprotocol::config_digest::sha256(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Where tcs-cfge keeps what it remembers between sessions.
///
/// `None` where neither `XDG_STATE_HOME` nor `HOME` says: an editor with
/// nowhere to put a history still edits, and what is lost is undo across a
/// crash. Saying so would be saying it to somebody who cannot act on it.
///
/// # Returns
///
/// The directory, or `None` where the environment does not say.
pub fn state_dir() -> Option<PathBuf> {
    // Under test, a directory of this process's own, whatever the environment
    // says. The editor writes a history on every edit, so a test run that used
    // the real one would leave its litter in the state directory of whoever
    // ran it -- and a test that pointed the environment somewhere instead
    // would be pointing it there for every other test in the process.
    #[cfg(test)]
    {
        Some(tests_state_dir().clone())
    }

    #[cfg(not(test))]
    said_by(std::env::var_os("XDG_STATE_HOME"), std::env::var_os("HOME"))
}

/// The state directory of a test process: `tcs-cfge-tests-<pid>` in the
/// temporary directory, the same one for every test in the process, because
/// the editor's tests reopen a history one editor wrote in another.
///
/// Removed when the process exits, after its last test, so that a test run
/// leaves nothing behind it. A run that never got that far -- killed, or
/// aborted -- leaves its directory, and the first test process after it
/// removes every one whose process is gone.
///
/// # Returns
///
/// The directory's path. It is named, not made: whatever writes a history
/// there makes it.
#[cfg(test)]
fn tests_state_dir() -> &'static PathBuf {
    static DIRECTORY: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

    extern "C" fn remove_at_exit() {
        if let Some(directory) = DIRECTORY.get() {
            let _ = std::fs::remove_dir_all(directory);
        }
    }

    DIRECTORY.get_or_init(|| {
        let temp = std::env::temp_dir();
        remove_abandoned(&temp, Path::new("/proc"));
        // Once, here, under the OnceLock.
        tcsos::process::at_exit(remove_at_exit);
        temp.join(format!("tcs-cfge-tests-{}", std::process::id()))
    })
}

/// Removes the state directories of test processes that have gone.
///
/// # Arguments
///
/// * `temp`  - Where they are: the temporary directory.
/// * `procs` - Where the running processes are, one directory each, named
///             by its id: `/proc`.
#[cfg(test)]
fn remove_abandoned(temp: &Path, procs: &Path) {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|name| name.strip_prefix("tcs-cfge-tests-"))
            .and_then(|pid| pid.parse::<u32>().ok())
        else {
            continue;
        };
        if pid != std::process::id()
            && !tcsos::fs::path_exists(procs.join(pid.to_string()))
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The rule itself, given what the environment says.
///
/// Apart from [`state_dir`] so that it can be checked: `$XDG_STATE_HOME` where
/// that is set to an absolute path, `~/.local/state` where it is not, and
/// nowhere at all where neither is said -- which is a session with no history
/// and an editor that still edits.
///
/// An `XDG_STATE_HOME` that is not absolute is ignored rather than resolved,
/// which is what the specification says to do with a relative one.
///
/// # Arguments
///
/// * `xdg`  - The value of `XDG_STATE_HOME`, if it is set.
/// * `home` - The value of `HOME`, if it is set.
///
/// # Returns
///
/// The state directory, or `None` where neither says.
fn said_by(
    xdg: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    if let Some(said) = xdg {
        let said = PathBuf::from(said);
        if said.is_absolute() {
            return Some(said.join("tcs-cfge"));
        }
    }
    home.map(|home| PathBuf::from(home).join(".local/state/tcs-cfge"))
}

/// The file this configuration's history goes in.
///
/// `None` where there is nowhere to keep one: see [`state_dir`].
pub fn journal_for(configuration: &Path) -> Option<PathBuf> {
    Some(journal_in(&state_dir()?, configuration))
}

/// The same, in a directory given rather than found.
///
/// Every function here has this shape: one that asks where the state
/// directory is, and one that is told. The telling is what the tests use, and
/// not as a convenience -- a test that set `XDG_STATE_HOME` would be setting
/// it for every other test in the process, and the editor writes a history on
/// every edit, so the tests would be writing into each other's directories as
/// they were being deleted.
///
/// # Arguments
///
/// * `directory`     - The state directory.
/// * `configuration` - The configuration's path, relative or absolute.
///
/// # Returns
///
/// The history file: the configuration's stem with anything not alphanumeric,
/// `-` or `_` made `_`, and a digest of its absolute path.
pub fn journal_in(directory: &Path, configuration: &Path) -> PathBuf {
    let whole = absolute(configuration);
    let stem = whole
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "configuration".to_string());
    let stem: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();

    directory.join(format!("{stem}-{:016x}.yaml", digest(&whole)))
}

/// The configuration's path, made absolute without asking the disk.
///
/// Absolute because the digest is of a path and two names for one file must
/// digest alike: `graph.ytcs` and `./graph.ytcs` in one directory are one
/// configuration and must find one history. Not canonicalised, which would
/// ask the disk and fail for a configuration that does not exist yet -- which
/// is exactly the case of a new one.
///
/// # Arguments
///
/// * `path` - The configuration's path, relative to the working directory or
///            absolute.
///
/// # Returns
///
/// The absolute path, with `.` and `..` resolved by the text alone.
fn absolute(path: &Path) -> PathBuf {
    let whole = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(here) => here.join(path),
            Err(_) => path.to_path_buf(),
        }
    };

    // And tidied, because the digest is of the text: `graph.ytcs`,
    // `./graph.ytcs` and `vehicles/../graph.ytcs` are one configuration, and
    // three histories for it would be three answers to one question. Tidied
    // here rather than by asking the disk, which is what canonicalising does
    // and which fails for a configuration that does not exist yet -- exactly
    // the case of a new one.
    let mut tidy = PathBuf::new();
    for part in whole.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                // Only where there is something to go up from: `/..` is `/`,
                // and a `..` that walked off the top would be a path this had
                // invented.
                if tidy.parent().is_some() {
                    tidy.pop();
                }
            }
            other => tidy.push(other.as_os_str()),
        }
    }
    tidy
}

/// FNV-1a over the path's bytes.
///
/// Written out rather than taken from the standard library on purpose: see the
/// module comment. It has to give the same answer next year.
///
/// # Arguments
///
/// * `path` - The path to digest.
///
/// # Returns
///
/// The 64-bit FNV-1a hash of the path's text.
fn digest(path: &Path) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.as_os_str().to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

/// Reads this configuration's history, where there is one.
///
/// `None` for every way of not having one, and none of them is worth a word to
/// the person at the keyboard: no state directory, no file, a file that cannot
/// be read, a file that is a history of something else. The last is the one
/// worth naming -- a digest collision, or a file somebody copied in -- and the
/// answer is the same as for a damaged one: the work is open and correct, and
/// what is lost is the undo.
#[cfg(test)]
pub fn read(configuration: &Path) -> Option<Journal> {
    read_in(&state_dir()?, configuration)
}

/// The same, in a directory given rather than found.
///
/// # Arguments
///
/// * `directory`     - The state directory.
/// * `configuration` - The configuration whose history is wanted.
///
/// # Returns
///
/// The journal, or `None` if there is no history for this configuration.
#[cfg(test)]
pub fn read_in(directory: &Path, configuration: &Path) -> Option<Journal> {
    kept_in(directory, configuration).map(|kept| kept.journal)
}

/// Reads this configuration's history whole, with what the files held of it.
///
/// # Arguments
///
/// * `configuration` - The configuration whose history is wanted.
///
/// # Returns
///
/// The history, or `None` as for [`read`].
pub fn kept(configuration: &Path) -> Option<Kept> {
    kept_in(&state_dir()?, configuration)
}

/// The same, in a directory given rather than found.
///
/// # Arguments
///
/// * `directory`     - The state directory.
/// * `configuration` - The configuration whose history is wanted.
///
/// # Returns
///
/// The history, or `None` as for [`read`].
pub fn kept_in(directory: &Path, configuration: &Path) -> Option<Kept> {
    let text =
        std::fs::read_to_string(journal_in(directory, configuration)).ok()?;
    let kept: Kept = serde_norway::from_str(&text).ok()?;
    (kept.configuration == absolute(configuration)).then_some(kept)
}

/// Writes this configuration's history, or says what stopped it.
///
/// The directory is made if it is not there, this being the first thing to use
/// it.
///
/// # Arguments
///
/// * `configuration` - The configuration the history is of.
/// * `journal`       - The history.
/// * `on_disk`       - What the files hold of it.
///
/// # Errors
///
/// A message if there is no state directory, or as for [`write_in`].
pub fn write(
    configuration: &Path,
    journal: &Journal,
    on_disk: &OnDisk,
) -> Result<(), String> {
    let Some(directory) = state_dir() else {
        return Err(
            "there is nowhere to keep a history: neither XDG_STATE_HOME \
                    nor HOME is set"
                .to_string(),
        );
    };
    write_in(&directory, configuration, journal, on_disk)
}

/// The same, in a directory given rather than found.
///
/// # Arguments
///
/// * `directory`     - The state directory, made if it is not there.
/// * `configuration` - The configuration the history is of.
/// * `journal`       - The history.
/// * `on_disk`       - What the files hold of it.
///
/// # Errors
///
/// A message if the directory cannot be made, the history cannot be serialised,
/// or the file cannot be written.
pub fn write_in(
    directory: &Path,
    configuration: &Path,
    journal: &Journal,
    on_disk: &OnDisk,
) -> Result<(), String> {
    let path = journal_in(directory, configuration);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("{} cannot be made: {e}", parent.display()))?;
    }

    let kept = Kept {
        configuration: absolute(configuration),
        journal: journal.clone(),
        on_disk: on_disk.clone(),
    };
    let text = serde_norway::to_string(&kept).map_err(|why| why.to_string())?;
    crate::save::write_atomically(&path, text.as_bytes())
        .map_err(|why| why.to_string())
}

/// Throws this configuration's history away.
///
/// For a clean exit. Nothing is said about a failure: the session is over, the
/// configuration is written, and a message nobody will read is a message.
pub fn forget(configuration: &Path) {
    if let Some(directory) = state_dir() {
        forget_in(&directory, configuration);
    }
}

/// The same, in a directory given rather than found.
pub fn forget_in(directory: &Path, configuration: &Path) {
    let _ = std::fs::remove_file(journal_in(directory, configuration));
}

/// Deletes the histories that have outlived their use.
///
/// Two kinds, and the second is the one nothing else would do: a history older
/// than a week, and one whose configuration is no longer where it was. A
/// configuration is free to be deleted or renamed by anything at all, and the
/// editor is the only thing that would ever notice its history was left
/// behind.
///
/// Silent about failures for the reason [`forget`] is: nobody can act on
/// them.
///
/// # Arguments
///
/// * `now` - The time to measure a history's age from.
///
/// # Returns
///
/// How many histories were deleted, which is what a caller would log.
pub fn prune(now: SystemTime) -> usize {
    match state_dir() {
        Some(directory) => prune_in(&directory, now),
        None => 0,
    }
}

/// The same, in a directory given rather than found.
///
/// # Arguments
///
/// * `directory` - The state directory.
/// * `now`       - The time to measure a history's age from.
///
/// # Returns
///
/// How many histories were deleted.
pub fn prune_in(directory: &Path, now: SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return 0;
    };

    let mut gone = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("yaml") {
            continue;
        }

        let stale = entry
            .metadata()
            .and_then(|about| about.modified())
            .map(|when| {
                now.duration_since(when)
                    .map(|since| since > KEPT_FOR)
                    .unwrap_or(false)
            })
            .unwrap_or(false);

        // A history of a configuration that is not there any more. A file that
        // cannot be read at all is left alone: it is not this function's to
        // decide that somebody else's file in this directory is rubbish.
        let orphaned = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_norway::from_str::<Kept>(&text) {
                Ok(kept) => !tcsos::fs::path_exists(&kept.configuration),
                Err(_) => false,
            },
            Err(_) => false,
        };

        if (stale || orphaned) && std::fs::remove_file(&path).is_ok() {
            gone += 1;
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Edit;

    /// A test process removes the state directories of test processes that
    /// have gone, and only those: not its own, not a running one's, and
    /// nothing that is not one.
    ///
    /// Asked of a temporary directory made to look like `/proc`, of the test's
    /// own, so that what is running is what the test says.
    #[test]
    fn a_test_process_removes_the_directories_of_those_gone() {
        let temp = tempfile::tempdir().expect("a directory");
        let procs = tempfile::tempdir().expect("a directory");
        let running = 4242;
        std::fs::create_dir(procs.path().join(running.to_string()))
            .expect("a process");
        for name in [
            "tcs-cfge-tests-4241".to_string(),
            format!("tcs-cfge-tests-{running}"),
            format!("tcs-cfge-tests-{}", std::process::id()),
            "tcs-cfge-tests-notapid".to_string(),
            "other".to_string(),
        ] {
            std::fs::create_dir(temp.path().join(name)).expect("made");
        }

        remove_abandoned(temp.path(), procs.path());

        let mut left: Vec<String> = std::fs::read_dir(temp.path())
            .expect("read")
            .map(|e| e.expect("entry").file_name().into_string().unwrap())
            .collect();
        left.sort();
        let mut expected = vec![
            "other".to_string(),
            format!("tcs-cfge-tests-{}", std::process::id()),
            format!("tcs-cfge-tests-{running}"),
            "tcs-cfge-tests-notapid".to_string(),
        ];
        expected.sort();
        assert_eq!(left, expected, "only the one whose process is gone goes");
    }

    /// A history is kept away from the configuration, named after it, and
    /// thrown away when nobody is coming back for it.
    ///
    /// One test and not five, and told where to put things rather than setting
    /// `XDG_STATE_HOME`: the environment is the process's, the editor writes a
    /// history on every edit, and tests run at the same time -- so a test that
    /// set it would have every other test in the binary writing into a
    /// directory it was about to delete.
    #[test]
    fn a_history_is_kept_away_from_the_configuration_and_pruned() {
        let where_ = tempfile::tempdir().expect("a directory");
        let state = where_.path().join("state");
        let one = where_.path().join("vehicles/aurora/graph.ytcs");
        let two = where_.path().join("vehicles/borealis/graph.ytcs");

        // Named after the configuration, so a person can tell what is what,
        // and digested so that two files of one name are two histories.
        let named = journal_in(&state, &one);
        assert!(
            named
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("graph-"),
            "{named:?}"
        );
        assert_eq!(named.parent(), Some(state.as_path()));
        assert_ne!(named, journal_in(&state, &two));
        // And the same answer every time, which is what finding one again
        // depends on.
        assert_eq!(named, journal_in(&state, &one));
        // A relative name and an absolute one are one configuration: the
        // digest is of the absolute path.
        let here = std::env::current_dir().expect("somewhere to stand");
        assert_eq!(
            journal_in(&state, Path::new("./graph.ytcs")),
            journal_in(&state, &here.join("graph.ytcs"))
        );

        // Nothing to read before anything is written, and a history written
        // comes back as what it was.
        assert!(read_in(&state, &one).is_none());
        let mut journal = Journal::new();
        journal.record(Edit::AddNode {
            name: "sensor".to_string(),
            node_type: "i2c".to_string(),
            home: None,
        });
        std::fs::create_dir_all(one.parent().unwrap())
            .expect("the vehicle's own");
        std::fs::write(&one, "").expect("a configuration");
        write_in(&state, &one, &journal, &OnDisk::default())
            .expect("the history is written");
        assert!(tcsos::fs::path_exists(&named), "{named:?}");
        assert_eq!(read_in(&state, &one).map(|kept| kept.depth()), Some(1));

        // A history of another configuration is not this one's, however it
        // came to be under this name: a digest collision, or a file somebody
        // copied in.
        let elsewhere = Kept {
            configuration: two.clone(),
            journal: journal.clone(),
            on_disk: OnDisk::default(),
        };
        std::fs::write(&named, serde_norway::to_string(&elsewhere).unwrap())
            .expect("a file of somebody else's");
        assert!(
            read_in(&state, &one).is_none(),
            "a history belongs to one configuration"
        );
        write_in(&state, &one, &journal, &OnDisk::default())
            .expect("written again");

        // A clean exit throws it away.
        forget_in(&state, &one);
        assert!(!tcsos::fs::path_exists(&named));

        // Pruned when the configuration is gone, whatever its age: nothing
        // else would ever notice, a configuration being free to be deleted or
        // renamed by anything at all.
        write_in(&state, &one, &journal, &OnDisk::default())
            .expect("written again");
        std::fs::remove_file(&one).expect("the configuration goes");
        assert_eq!(prune_in(&state, SystemTime::now()), 1);
        assert!(!tcsos::fs::path_exists(&named));

        // And pruned when it is old: a crash a fortnight ago is not an undo
        // anybody is waiting for.
        std::fs::write(&one, "").expect("a configuration again");
        write_in(&state, &one, &journal, &OnDisk::default())
            .expect("written again");
        let fortnight =
            SystemTime::now() + Duration::from_secs(14 * 24 * 60 * 60);
        assert_eq!(prune_in(&state, fortnight), 1);
        assert!(!tcsos::fs::path_exists(&named));

        // A young one whose configuration is there is left alone. That is the
        // history of a session that ended badly, and it is the one somebody
        // will want.
        write_in(&state, &one, &journal, &OnDisk::default())
            .expect("written again");
        assert_eq!(prune_in(&state, SystemTime::now()), 0);
        assert!(tcsos::fs::path_exists(&named));

        // And nothing this does not understand is touched, whatever is in it:
        // it is not the prune's place to decide that somebody else's file is
        // rubbish.
        let theirs = state.join("notes.yaml");
        std::fs::write(&theirs, "not a history\n").expect("somebody's file");
        prune_in(&state, SystemTime::now());
        assert!(tcsos::fs::path_exists(&theirs));
    }

    /// Where the state directory is, which is the one thing the environment
    /// decides.
    ///
    /// The rule is asked directly rather than through the environment, which
    /// is the process's and not a test's to set -- and which `state_dir`
    /// ignores under test anyway, so that a test run leaves nothing in the
    /// state directory of whoever ran it.
    #[test]
    fn the_state_directory_is_the_one_the_specification_names() {
        use std::ffi::OsString;

        // What the specification names, where it is set.
        assert_eq!(
            said_by(Some(OsString::from("/home/a/.local/state")), None),
            Some(PathBuf::from("/home/a/.local/state/tcs-cfge"))
        );
        // And where it is not: the default the specification gives.
        assert_eq!(
            said_by(None, Some(OsString::from("/home/a"))),
            Some(PathBuf::from("/home/a/.local/state/tcs-cfge"))
        );
        // A relative one is ignored rather than resolved, which is what the
        // specification says to do with it.
        assert_eq!(
            said_by(
                Some(OsString::from("state")),
                Some(OsString::from("/home/a"))
            ),
            Some(PathBuf::from("/home/a/.local/state/tcs-cfge"))
        );
        // And neither: nowhere to keep a history. The editor still edits, and
        // what is lost is undo across a crash.
        assert_eq!(said_by(None, None), None);
    }

    /// A history written before the editor moved to serde_norway still
    /// reads, and is written back the same.
    ///
    /// The text is what serde_yaml wrote, taken from the last build that
    /// used it: tags, a null, a quoted value and a block of two lines, which
    /// are the shapes a journal's edits take. serde_norway is the maintained
    /// fork of serde_yaml, and an editor that lost its undo history across
    /// the change would be losing exactly what the history is kept for.
    #[test]
    fn a_history_serde_yaml_wrote_still_reads() {
        const WRITTEN: &str = r#"configuration: /home/operator/vehicle.ytcs
journal:
  done:
  - !AddNode
    name: sensor
    node_type: i2c
  - !SetAttribute
    node: sensor
    attribute: address
    was: null
    now: '0x48'
  - !AddLink
    link:
      from: sensor
      to: zone
      input: in0
  - !SetNodeComment
    node: sensor
    was: null
    now: |-
      The forward sensor.
      Two bytes, unsigned: 'big end first'.
  - !RenameNode
    was: sensor
    now: temp_1
  cursor: 5
"#;
        let kept: Kept = serde_norway::from_str(WRITTEN).expect("it reads");
        assert_eq!(
            kept.configuration,
            PathBuf::from("/home/operator/vehicle.ytcs")
        );
        assert_eq!(
            kept.journal.depth(),
            5,
            "every edit, and the cursor after them"
        );
        assert_eq!(
            serde_norway::to_string(&kept).expect("it writes"),
            WRITTEN,
            "written back the same"
        );
    }
}
