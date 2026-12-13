//! A configuration as tcsload reads it and tcspecial receives it: the
//! serialized form of a configuration that has been read and checked, with
//! its checksum, the signature of the files it was read from.
//!
//! tcspecial does not read configuration files itself. The code that reads
//! YAML and XML, follows includes and checks what they say is most of a
//! megabyte, and every byte of tcspecial's code is locked into RAM for as
//! long as it runs, while a configuration is read only as tcspecial starts
//! and just before it takes a RESTART. So a program of its own, tcsload,
//! reads and checks the files and writes what it found on its standard
//! output in the form this module defines, and tcspecial reads that: see
//! "Configurations read by tcsload" in `docs/tcspecial-design.rst`.
//!
//! The form is public. It is JSON, one [`Loaded`] document, whose first
//! member says which version of the form it is, [`FORMAT`]. A reader of
//! another version refuses it by that number before it reads anything else,
//! so that a tcsload and a tcspecial from different builds say so in those
//! words rather than in a parser's. Anything that wants a configuration as
//! tcspecial would run it -- a ground tool, a test -- may run tcsload and
//! read its answer with [`of_text`].
//!
//! [`FORMAT`]: crate::loaded::FORMAT
//! [`Loaded`]: crate::loaded::Loaded
//! [`of_text`]: crate::loaded::of_text

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config_digest::ConfigDigest;
use crate::graph::Graph;
use crate::simulate::Run;

/// The version of the form [`Loaded`] is written in. Raised whenever a
/// change to it, or to anything in [`Graph`], would let an older reader
/// misread a newer answer.
pub const FORMAT: u32 = 1;

/// The program that reads configurations for tcspecial, found beside
/// tcspecial's own executable.
pub const PROGRAM: &str = "tcsload";

/// The most of tcsload's answer a reader takes. Far more than any
/// configuration needs -- the largest shipped example's answer is a few tens
/// of kilobytes -- and there so that a tcsload gone wrong cannot have
/// tcspecial take memory without end.
pub const MOST_BYTES: usize = 16 * 1024 * 1024;

/// A configuration read and checked: tcsload's answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Loaded {
    /// The version of this form, [`FORMAT`] as it is written.
    pub format: u32,
    /// The configuration's top file, as tcsload was given it or found it.
    pub path: PathBuf,
    /// The run's simulator file and the simulation mode it states, where
    /// tcsload was asked for the configuration on tcspecial's command line;
    /// `None` for one read from the store, which the run's file does not
    /// describe.
    pub run: Option<Run>,
    /// What tcs-verify says of the configuration that stops a start, each
    /// line with its file and line number, where tcsload was asked to verify
    /// it; empty where it found nothing that does or was not asked. A
    /// warning tcspecial runs with is among the outcome's warnings instead.
    pub verified: Vec<String>,
    /// What was read, or why nothing could be.
    pub outcome: Outcome,
}

/// What tcsload made of a configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// It was read: boxed, since it is far larger than a refusal.
    Read(Box<Read>),
    /// It could not be read, or its simulator file could not be, each
    /// reason a line beginning with the file it is about.
    Refused(Vec<String>),
}

/// A configuration that was read, and what is wrong with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Read {
    /// Its checksum, computed from what its files say: the signature of the
    /// input files, as 32 lower-case hex digits. A reader checks it against
    /// [`Read::graph`] with [`crate::config_digest::digest_of_graph`], so
    /// that the configuration it runs is the one whose checksum it reports.
    #[serde(with = "hex_digest")]
    pub digest: ConfigDigest,
    /// What it says.
    pub graph: Graph,
    /// Every problem that stops it running aboard, each a line beginning
    /// with its file; none where it may run.
    pub problems: Vec<String>,
    /// Every problem that does not, each a line beginning with its file.
    pub warnings: Vec<String>,
}

/// Why an answer could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreadable {
    /// It is in another version of the form.
    Format(u32),
    /// It is not an answer in this form at all.
    Malformed(String),
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unreadable::Format(format) => write!(
                f,
                "it is in version {format} of the form, and this reads \
                 version {FORMAT}: {PROGRAM} and the program reading it are \
                 from different builds, and must be installed together"
            ),
            Unreadable::Malformed(why) => {
                write!(
                    f,
                    "it is not a configuration as {PROGRAM} writes one: {why}"
                )
            }
        }
    }
}

/// The first member of an answer, read on its own so that another version
/// is refused by its number.
#[derive(Deserialize)]
struct Version {
    /// [`Loaded::format`].
    format: u32,
}

/// Writes an answer in the public form.
///
/// # Arguments
///
/// * `loaded` - The answer.
///
/// # Returns
///
/// Its text.
pub fn to_text(loaded: &Loaded) -> String {
    // Nothing in Loaded can fail to serialize: its maps are keyed by text,
    // and Named's pairs are written as a list.
    serde_json::to_string(loaded).expect("an answer always serializes")
}

/// Reads an answer in the public form.
///
/// # Arguments
///
/// * `text` - What tcsload wrote.
///
/// # Returns
///
/// The answer.
///
/// # Errors
///
/// [`Unreadable::Format`] for an answer in another version of the form,
/// and [`Unreadable::Malformed`] for one that is not an answer at all.
pub fn of_text(text: &[u8]) -> Result<Loaded, Unreadable> {
    let version: Version = serde_json::from_slice(text)
        .map_err(|e| Unreadable::Malformed(e.to_string()))?;
    if version.format != FORMAT {
        return Err(Unreadable::Format(version.format));
    }
    serde_json::from_slice(text)
        .map_err(|e| Unreadable::Malformed(e.to_string()))
}

/// How [`Read::digest`] is written: as tcs-verify prints a checksum and a
/// beacon carries it, so that a person reading an answer can compare them.
mod hex_digest {
    use serde::{de, Deserialize, Deserializer, Serializer};

    use crate::config_digest::ConfigDigest;

    /// Writes the checksum as 32 lower-case hex digits.
    ///
    /// # Arguments
    ///
    /// * `digest` - The checksum.
    /// * `to`     - Where it is written.
    ///
    /// # Returns
    ///
    /// What the serializer returns.
    ///
    /// # Errors
    ///
    /// The serializer's.
    pub fn serialize<S: Serializer>(
        digest: &ConfigDigest,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        to.collect_str(digest)
    }

    /// Reads a checksum written as 32 lower-case hex digits.
    ///
    /// # Arguments
    ///
    /// * `from` - Where it is read from.
    ///
    /// # Returns
    ///
    /// The checksum.
    ///
    /// # Errors
    ///
    /// Where it is not 32 lower-case hex digits.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<ConfigDigest, D::Error> {
        let said = String::deserialize(from)?;
        ConfigDigest::of_hex(&said).ok_or_else(|| {
            de::Error::custom(format!(
                "{said:?} is not a checksum: 32 lower-case hex digits"
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer with a configuration in it: one example's, as the files
    /// say it.
    ///
    /// # Returns
    ///
    /// The answer.
    fn answer() -> Loaded {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/ping/ping.ytcs");
        let graph = Graph::load(&path).expect("the example loads");
        Loaded {
            format: FORMAT,
            path,
            run: None,
            verified: Vec::new(),
            outcome: Outcome::Read(Box::new(Read {
                digest: crate::config_digest::digest_of_graph(&graph)
                    .expect("a checksum"),
                graph,
                problems: Vec::new(),
                warnings: vec!["a warning".to_string()],
            })),
        }
    }

    /// What is written is read back as it was, the configuration and its
    /// checksum with it.
    #[test]
    fn an_answer_is_read_back_as_it_was_written() {
        let answer = answer();
        assert_eq!(of_text(to_text(&answer).as_bytes()), Ok(answer));
    }

    /// The checksum is written as tcs-verify prints it.
    #[test]
    fn the_checksum_is_written_as_hex() {
        let answer = answer();
        let Outcome::Read(read) = &answer.outcome else {
            unreachable!()
        };
        assert!(to_text(&answer)
            .contains(&format!("\"digest\":\"{}\"", read.digest)));
    }

    /// An answer in another version of the form is refused by its number.
    #[test]
    fn another_version_is_refused_by_its_number() {
        let text = to_text(&answer()).replacen(
            &format!("\"format\":{FORMAT}"),
            "\"format\":99",
            1,
        );
        assert_eq!(of_text(text.as_bytes()), Err(Unreadable::Format(99)));
    }

    /// Text that is not an answer is refused as such.
    #[test]
    fn what_is_not_an_answer_is_refused() {
        assert!(matches!(
            of_text(b"{\"format\":1}"),
            Err(Unreadable::Malformed(_))
        ));
        assert!(matches!(
            of_text(b"not json"),
            Err(Unreadable::Malformed(_))
        ));
    }
}
