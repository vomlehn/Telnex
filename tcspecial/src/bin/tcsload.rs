//! tcsload: reads a configuration for tcspecial, and checks it, so that
//! tcspecial need not carry the code that does.
//!
//! ```text
//! tcsload [--types=TYPE,...] [--verify] CONFIGURATION
//! tcsload [--types=TYPE,...] --kept STORE CHECKSUM
//! ```
//!
//! The first reads the configuration on tcspecial's command line, with the
//! run's simulator file; the second, the configuration a store keeps under
//! a checksum. `--types` names the optional device types the tcspecial
//! asking has, every one where it is left out, and `--verify` adds what
//! tcs-verify says of the file. The answer is written on standard output in
//! tcsprotocol's public form, `tcsprotocol::loaded`, whether or not the
//! configuration could be read: a configuration that cannot be is an
//! answer, saying why. Only a command line it cannot follow, status 2, or
//! an answer it cannot write, status 1, is a failure of tcsload's own.
//!
//! It is not locked into memory, as tcspecial is: it runs for a moment, and
//! memory it cannot have is one more way it fails, which tcspecial reports.
//! See "Configurations read by tcsload" in `docs/tcspecial-design.rst`.

use std::io::Write;
use std::path::PathBuf;

use tcsos::process::ExitCode;
use tcsprotocol::config_digest::ConfigDigest;
use tcsverify::load::{load, Request};

/// How it is run, said where its command line cannot be followed.
const USAGE: &str = "usage: tcsload [--types=TYPE,...] [--verify] CONFIGURATION
       tcsload [--types=TYPE,...] --kept STORE CHECKSUM";

/// Reads its command line.
///
/// # Arguments
///
/// * `args` - Its arguments, without its own name.
///
/// # Returns
///
/// What it is asked to read, and the device types named, `None` where
/// `--types` was not given.
///
/// # Errors
///
/// What is wrong with the command line, in its user's terms.
fn asked(args: Vec<String>) -> Result<(Request, Option<Vec<String>>), String> {
    let mut types = None;
    let mut verify = false;
    let mut kept = false;
    let mut rest = Vec::new();
    for arg in args {
        if let Some(named) = arg.strip_prefix("--types=") {
            types = Some(
                named
                    .split(',')
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .collect(),
            );
        } else if arg == "--verify" {
            verify = true;
        } else if arg == "--kept" {
            kept = true;
        } else if arg.starts_with("--") {
            return Err(format!("{arg} is not an option tcsload takes"));
        } else {
            rest.push(arg);
        }
    }
    let request = match (kept, rest.as_slice()) {
        (false, [path]) => Request::CommandLine {
            path: PathBuf::from(path),
            verify,
        },
        (true, [store, digest]) if !verify => Request::Kept {
            store: PathBuf::from(store),
            digest: ConfigDigest::of_hex(digest).ok_or_else(|| {
                format!("{digest} is not a checksum: 64 lower-case hex digits")
            })?,
        },
        (true, [_, _]) => {
            return Err("--verify is for the command line's configuration, \
                        not one kept in a store"
                .to_string())
        }
        _ => {
            return Err("give it one configuration, or --kept, a store and a \
                         checksum"
                .to_string())
        }
    };
    Ok((request, types))
}

/// Reads what its command line names, and writes its answer.
///
/// # Returns
///
/// Success where the answer was written; 2 for a command line it cannot
/// follow and failure for an answer it cannot write, each said on stderr.
fn main() -> ExitCode {
    let (request, types) = match asked(tcsos::env::args().skip(1).collect()) {
        Ok(asked) => asked,
        Err(why) => {
            eprintln!("tcsload: {why}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let built: Vec<&str> = match &types {
        Some(types) => types.iter().map(String::as_str).collect(),
        None => tcsprotocol::graph::built::OPTIONAL_TYPES.to_vec(),
    };
    let answer = tcsprotocol::loaded::to_text(&load(&request, &built));
    let mut out = std::io::stdout().lock();
    match out.write_all(answer.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("tcsload: its answer could not be written: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each form of the command line is read as what it asks.
    #[test]
    fn each_form_is_read() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            asked(args(&["--types=i2c,spi", "--verify", "a.ytcs"])),
            Ok((
                Request::CommandLine {
                    path: PathBuf::from("a.ytcs"),
                    verify: true
                },
                Some(vec!["i2c".to_string(), "spi".to_string()])
            ))
        );
        assert_eq!(
            asked(args(&["--types=", "a.ytcs"])),
            Ok((
                Request::CommandLine {
                    path: PathBuf::from("a.ytcs"),
                    verify: false
                },
                Some(Vec::new())
            ))
        );
        let digest = "0123456789abcdef".repeat(4);
        let digest = digest.as_str();
        assert!(matches!(
            asked(args(&["--kept", "/store", digest])),
            Ok((Request::Kept { .. }, None))
        ));
        assert!(asked(args(&["--kept", "/store", "nothex"])).is_err());
        assert!(asked(args(&["--verify", "--kept", "/s", digest])).is_err());
        assert!(asked(args(&["--frob", "a.ytcs"])).is_err());
        assert!(asked(args(&[])).is_err());
    }
}
