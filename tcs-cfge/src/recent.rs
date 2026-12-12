//! The configurations last worked on, for File > Open recent.
//!
//! Kept in a file of the editor's own, `recent`, beside its settings in
//! `~/.tcs/tcs-cfge`, one session a line: the configuration's full path, and,
//! where the session edited its simulator file too, a tab and that file's.
//! Not among the settings, which tcspecial's visual window reads as well
//! (see `tcs_diagram::settings`) and which have nothing to do with which
//! files this person opened.
//!
//! Newest first, each configuration once, and at most [`MOST`]: a list
//! longer than a menu shows is a list nobody reads to the end.

use std::path::{Path, PathBuf};

/// The most sessions the list keeps.
pub const MOST: usize = 10;

/// What the file is called, in the editor's own directory.
const FILE: &str = "recent";

/// One session the list keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    /// The configuration, by its full path.
    pub configuration: PathBuf,
    /// The simulator file edited with it, by its full path, if one was.
    pub simulator: Option<PathBuf>,
}

impl Recent {
    /// How the menu shows it: the configuration's path, and the simulator
    /// file's name after it where there is one.
    ///
    /// # Returns
    ///
    /// The words.
    pub fn title(&self) -> String {
        match &self.simulator {
            Some(simulator) => format!(
                "{} + {}",
                self.configuration.display(),
                simulator
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into())
            ),
            None => self.configuration.display().to_string(),
        }
    }
}

/// The list with one session put first: taken out from wherever it was
/// further down, and the oldest let go past [`MOST`].
///
/// # Arguments
///
/// * `list` - The list as it is.
/// * `now`  - The session just opened, begun or saved.
///
/// # Returns
///
/// The list as it is to be.
pub fn added(list: &[Recent], now: Recent) -> Vec<Recent> {
    let mut kept = Vec::with_capacity(MOST);
    kept.push(now);
    for one in list {
        if kept.len() == MOST {
            break;
        }
        if one.configuration != kept[0].configuration {
            kept.push(one.clone());
        }
    }
    kept
}

/// Reads a list as the file holds it.
///
/// # Arguments
///
/// * `text` - The file's text.
///
/// # Returns
///
/// The sessions, in its order; a line with no path is passed over.
pub fn parsed(text: &str) -> Vec<Recent> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (configuration, simulator) = match line.split_once('\t') {
                Some((c, s)) if !s.is_empty() => (c, Some(PathBuf::from(s))),
                Some((c, _)) => (c, None),
                None => (line, None),
            };
            Recent {
                configuration: PathBuf::from(configuration),
                simulator,
            }
        })
        .take(MOST)
        .collect()
}

/// Writes a list as the file holds it.
///
/// # Arguments
///
/// * `list` - The sessions.
///
/// # Returns
///
/// The file's text.
pub fn written(list: &[Recent]) -> String {
    list.iter()
        .map(|one| match &one.simulator {
            Some(simulator) => format!(
                "{}\t{}\n",
                one.configuration.display(),
                simulator.display()
            ),
            None => format!("{}\n", one.configuration.display()),
        })
        .collect()
}

/// Where the list is kept.
///
/// # Returns
///
/// The file, or `None` where the editor's directory cannot be had.
#[cfg(not(test))]
fn path() -> Option<PathBuf> {
    crate::settings::directory().map(|directory| directory.join(FILE))
}

#[cfg(test)]
thread_local! {
    /// Where a test keeps the list, on its own thread: nowhere unless it
    /// says. The editor's tests open configurations as a person does, and
    /// must not put them in that person's own list.
    pub static KEPT_IN: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Where a test keeps the list: see [`KEPT_IN`].
///
/// # Returns
///
/// The file the test named, or `None`, keeping nothing.
#[cfg(test)]
fn path() -> Option<PathBuf> {
    KEPT_IN.with(|kept| kept.borrow().clone())
}

/// Reads the list kept.
///
/// # Returns
///
/// The sessions, newest first; none where there is no file yet.
pub fn load() -> Vec<Recent> {
    path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map_or_else(Vec::new, |text| parsed(&text))
}

/// Keeps a list, written atomically as the settings are.
///
/// # Arguments
///
/// * `list` - The sessions.
pub fn store(list: &[Recent]) {
    let Some(path) = path() else { return };
    if let Err(why) =
        crate::save::write_atomically(&path, written(list).as_bytes())
    {
        eprintln!("tcs-cfge: {} cannot be written: {why}", path.display());
    }
}

/// Puts a session first in the list kept.
///
/// # Arguments
///
/// * `configuration` - The configuration, as the session names it.
/// * `simulator`     - Its simulator file, if the session has one.
///
/// # Returns
///
/// The list as it now is.
pub fn remember(configuration: &Path, simulator: Option<&Path>) -> Vec<Recent> {
    let whole = |path: &Path| {
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
    };
    let list = added(
        &load(),
        Recent {
            configuration: whole(configuration),
            simulator: simulator.map(whole),
        },
    );
    store(&list);
    list
}

/// Takes a configuration out of the list kept: one that is no longer
/// there.
///
/// # Arguments
///
/// * `configuration` - Its full path, as the list has it.
///
/// # Returns
///
/// The list as it now is.
pub fn forget(configuration: &Path) -> Vec<Recent> {
    let list: Vec<Recent> = load()
        .into_iter()
        .filter(|one| one.configuration != configuration)
        .collect();
    store(&list);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session with no simulator file.
    ///
    /// # Arguments
    ///
    /// * `name` - The configuration's path.
    ///
    /// # Returns
    ///
    /// The session.
    fn alone(name: &str) -> Recent {
        Recent {
            configuration: PathBuf::from(name),
            simulator: None,
        }
    }

    /// A session goes first, once, and the list never holds more than
    /// MOST, the oldest going.
    #[test]
    fn the_newest_goes_first_once() {
        let list = added(&[alone("/a"), alone("/b"), alone("/c")], alone("/b"));
        assert_eq!(list, [alone("/b"), alone("/a"), alone("/c")]);
        let mut long = Vec::new();
        for n in 0..MOST {
            long = added(&long, alone(&format!("/{n}")));
        }
        let longer = added(&long, alone("/new"));
        assert_eq!(longer.len(), MOST);
        assert_eq!(longer[0], alone("/new"));
        assert_eq!(longer[MOST - 1], alone("/1"), "the oldest, /0, goes");
    }

    /// Remembering keeps the list in its file, newest first, and forgetting
    /// takes one out; a test that names no file keeps nothing.
    #[test]
    fn the_list_is_kept_in_its_file() {
        assert!(remember(Path::new("/a.ytcs"), None).len() == 1);
        assert!(load().is_empty(), "kept nowhere");
        let dir = tempfile::tempdir().expect("a directory");
        KEPT_IN.with(|kept| *kept.borrow_mut() = Some(dir.path().join(FILE)));
        remember(Path::new("/a.ytcs"), None);
        remember(Path::new("/b.ytcs"), Some(Path::new("/b-sim.yaml")));
        let list = load();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].configuration, PathBuf::from("/b.ytcs"));
        assert_eq!(forget(Path::new("/b.ytcs")), [alone("/a.ytcs")]);
    }

    /// The file says the same list back, a simulator file and all, and the
    /// menu names the simulator file by its name.
    #[test]
    fn the_file_says_the_list_back() {
        let both = Recent {
            configuration: PathBuf::from("/v/orbit.ytcs"),
            simulator: Some(PathBuf::from("/v/orbit-sim.yaml")),
        };
        let list = vec![both.clone(), alone("/v/plain.xtcs")];
        assert_eq!(parsed(&written(&list)), list);
        assert_eq!(both.title(), "/v/orbit.ytcs + orbit-sim.yaml");
        assert_eq!(parsed("\n\n/a\n"), [alone("/a")]);
    }
}
