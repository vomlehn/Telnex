//! What tcsload does: reads a configuration and checks it as tcspecial would
//! run it, giving its answer in tcsprotocol's public form,
//! [`tcsprotocol::loaded::Loaded`].
//!
//! Here rather than in tcsload's own source, so that tcspecial's tests can
//! ask the same thing of it without a process between, and so that the
//! checks a start makes -- [`problems_of`] and [`warnings_of`] -- are stated
//! once, beside tcs-verify's.

use std::path::{Path, PathBuf};

use tcsprotocol::config_digest::digest_of_graph;
use tcsprotocol::config_digest::ConfigDigest;
use tcsprotocol::graph::Graph;
use tcsprotocol::loaded::{Loaded, Outcome, Read, FORMAT};
use tcsprotocol::store::Store;

/// What tcsload is asked to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The configuration on tcspecial's command line, with the run's
    /// simulator file.
    CommandLine {
        /// Its top file.
        path: PathBuf,
        /// Whether to say what tcs-verify says of it as well.
        verify: bool,
    },
    /// A configuration kept in a store, by its checksum, which is computed
    /// again from its files and must be its name.
    Kept {
        /// The store's directory.
        store: PathBuf,
        /// The configuration's checksum.
        digest: ConfigDigest,
    },
}

/// Says what is wrong with a configuration, as a start checks it.
///
/// The same checks the ground tool runs, against the same code, and whether
/// a tcspecial with the optional device types `built` contains every type
/// the configuration has, which is tcs-verify's `--types`. A configuration
/// that arrived aboard unchecked is exactly the configuration that should
/// not open a bus.
///
/// # Arguments
///
/// * `path`  - The file it was read from, which each problem is said of.
/// * `graph` - What it says.
/// * `built` - The optional device types the tcspecial has.
///
/// # Returns
///
/// Every problem that stops it, each a line beginning with `path`; none
/// where it may run. One that does not stop it is [`warnings_of`]'s.
pub fn problems_of(path: &Path, graph: &Graph, built: &[&str]) -> Vec<String> {
    graph
        .check()
        .iter()
        .filter(|problem| problem.refused_aboard())
        .chain(tcsprotocol::graph::built::not_built(&graph.nodes, built).iter())
        .map(|problem| format!("{}: {}", path.display(), problem.describe()))
        .collect()
}

/// Says what is unfinished in a configuration that a start runs all the
/// same: a string or bytes with no most (see
/// [`tcsprotocol::graph::check::Problem::refused_aboard`]).
///
/// # Arguments
///
/// * `path`  - The file it was read from, which each warning is said of.
/// * `graph` - What it says.
///
/// # Returns
///
/// Each, a line beginning with `path`, for the log.
pub fn warnings_of(path: &Path, graph: &Graph) -> Vec<String> {
    graph
        .check()
        .iter()
        .filter(|problem| !problem.refused_aboard())
        .map(|problem| format!("{}: {}", path.display(), problem.describe()))
        .collect()
}

/// Reads and checks what `request` names.
///
/// # Arguments
///
/// * `request` - What to read.
/// * `built`   - The optional device types the tcspecial that asks has.
///
/// # Returns
///
/// The answer, in tcsprotocol's public form: what was read, or why nothing
/// could be.
pub fn load(request: &Request, built: &[&str]) -> Loaded {
    match request {
        Request::CommandLine { path, verify } => {
            let shown = |why: String| format!("{}: {why}", path.display());
            let (run, outcome) =
                match tcsprotocol::simulate::run_for(&path.to_string_lossy()) {
                    Ok(run) => (Some(run), read(path, built)),
                    // Without its mode the run cannot be judged, so nothing
                    // is read: what tcspecial would do with it depends on it.
                    Err(why) => (None, Outcome::Refused(vec![shown(why)])),
                };
            // What stops a start, and only that: a finding whose problem
            // tcspecial runs with -- a string or bytes with no most, a
            // terminal left unlinked -- is said in the log among the
            // warnings instead (see `warnings_of`), or a start would refuse
            // what `Problem::refused_aboard` says it runs.
            let verified = if *verify {
                crate::verify_built(
                    path,
                    None,
                    crate::Limits::EVERYTHING,
                    built,
                )
                .findings
                .iter()
                .filter(|finding| {
                    finding
                        .problem
                        .as_ref()
                        .is_none_or(|problem| problem.refused_aboard())
                })
                .map(|finding| finding.to_string())
                .collect()
            } else {
                Vec::new()
            };
            Loaded {
                format: FORMAT,
                path: path.clone(),
                run,
                verified,
                outcome,
            }
        }
        Request::Kept { store, digest } => {
            match Store::at(store).load(*digest) {
                Ok((graph, path)) => Loaded {
                    format: FORMAT,
                    outcome: checked(&path, graph, *digest, built),
                    path,
                    run: None,
                    verified: Vec::new(),
                },
                Err(why) => Loaded {
                    format: FORMAT,
                    path: store.clone(),
                    run: None,
                    verified: Vec::new(),
                    outcome: Outcome::Refused(vec![why]),
                },
            }
        }
    }
}

/// Reads the configuration at `path` and checks it.
///
/// # Arguments
///
/// * `path`  - Its top file.
/// * `built` - The optional device types the tcspecial has.
///
/// # Returns
///
/// What was read, or why it could not be.
fn read(path: &Path, built: &[&str]) -> Outcome {
    let shown = |why: String| {
        Outcome::Refused(vec![format!("{}: {why}", path.display())])
    };
    let graph = match Graph::load(path) {
        Ok(graph) => graph,
        Err(e) => return shown(e.to_string()),
    };
    match digest_of_graph(&graph) {
        Ok(digest) => checked(path, graph, digest, built),
        Err(e) => shown(e.to_string()),
    }
}

/// A configuration that was read, with its checks.
///
/// # Arguments
///
/// * `path`   - Its top file.
/// * `graph`  - What it says.
/// * `digest` - Its checksum.
/// * `built`  - The optional device types the tcspecial has.
///
/// # Returns
///
/// The outcome.
fn checked(
    path: &Path,
    graph: Graph,
    digest: ConfigDigest,
    built: &[&str],
) -> Outcome {
    Outcome::Read(Box::new(Read {
        digest,
        problems: problems_of(path, &graph, built),
        warnings: warnings_of(path, &graph),
        graph,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipped ping example.
    ///
    /// # Returns
    ///
    /// Its top file.
    fn ping() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/ping/ping.ytcs")
    }

    /// The command line's configuration is read with its run, and its
    /// checksum is the one its files give.
    #[test]
    fn the_command_line_configuration_is_read_with_its_run() {
        let path = ping();
        let loaded = load(
            &Request::CommandLine {
                path: path.clone(),
                verify: true,
            },
            &tcsprotocol::graph::built::OPTIONAL_TYPES,
        );
        assert_eq!(loaded.format, FORMAT);
        assert!(loaded.run.is_some());
        assert!(loaded.verified.is_empty(), "{:?}", loaded.verified);
        let Outcome::Read(read) = loaded.outcome else {
            panic!("not read: {:?}", loaded.outcome);
        };
        assert_eq!(
            read.digest,
            tcsprotocol::config_digest::digest_of_file(&path).expect("digest")
        );
        assert!(read.problems.is_empty(), "{:?}", read.problems);
    }

    /// A warning tcspecial runs with does not stop a start: a terminal
    /// left unlinked is said among the warnings, and not among what
    /// tcs-verify says refuses the configuration.
    #[test]
    fn a_terminal_left_unlinked_does_not_stop_a_start() {
        let dir = tempfile::tempdir().expect("a directory");
        let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/minimal");
        let text = tcsos::fs::read_to_string(example.join("minimal.ytcs"))
            .expect("the example");
        let unmarked = text.replace("        moc-in-optional: \"true\"\n", "");
        assert_ne!(unmarked, text, "the example marks its sensor's moc-in");
        let path = dir.path().join("minimal.ytcs");
        tcsos::fs::write(&path, unmarked).expect("written");
        tcsos::fs::copy(
            example.join("minimal-sim.yaml"),
            dir.path().join("minimal-sim.yaml"),
        )
        .expect("copied");

        let loaded = load(
            &Request::CommandLine { path, verify: true },
            &tcsprotocol::graph::built::OPTIONAL_TYPES,
        );
        assert!(loaded.verified.is_empty(), "{:?}", loaded.verified);
        let Outcome::Read(read) = loaded.outcome else {
            panic!("not read: {:?}", loaded.outcome);
        };
        assert!(read.problems.is_empty(), "{:?}", read.problems);
        assert!(
            read.warnings
                .iter()
                .any(|w| w.contains("nothing linked to its moc-in")),
            "{:?}",
            read.warnings
        );
    }

    /// A file that is not there is refused, saying which.
    #[test]
    fn a_missing_file_is_refused_by_name() {
        let loaded = load(
            &Request::CommandLine {
                path: PathBuf::from("/nonexistent/missing.ytcs"),
                verify: false,
            },
            &[],
        );
        let Outcome::Refused(why) = loaded.outcome else {
            panic!("read: {:?}", loaded.outcome);
        };
        assert!(why[0].starts_with("/nonexistent/missing.ytcs: "), "{why:?}");
    }

    /// A node of a type the tcspecial lacks is a problem that stops it.
    #[test]
    fn a_type_not_built_is_a_problem() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/thermostat/thermostat.ytcs");
        let loaded = load(
            &Request::CommandLine {
                path,
                verify: false,
            },
            &[],
        );
        let Outcome::Read(read) = loaded.outcome else {
            panic!("not read: {:?}", loaded.outcome);
        };
        assert!(!read.problems.is_empty());
    }

    /// A checksum the store does not keep is refused.
    #[test]
    fn a_checksum_not_kept_is_refused() {
        let dir = tempfile::tempdir().expect("a directory");
        let loaded = load(
            &Request::Kept {
                store: dir.path().to_path_buf(),
                digest: ConfigDigest([7; 32]),
            },
            &[],
        );
        assert!(matches!(loaded.outcome, Outcome::Refused(_)));
    }
}
