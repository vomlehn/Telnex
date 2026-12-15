//! No test of this crate writes a program and then runs it: the programs
//! the tests run are fixed files in `tests/programs`, and a test that needs
//! one under a name or in a place of its own links to it.
//!
//! A program a test writes can be refused when it is run. `exec` answers
//! `Text file busy` while anything holds the file open for writing, and a
//! fork made by another test's thread while the file is being written holds
//! a copy of the writing descriptor until that fork's own `exec`. Making a
//! file executable is how a test would write one, so none may.

use std::path::{Path, PathBuf};

/// Files that may make a program they write executable, each with why.
const EXCEPTED: &[(&str, &str)] = &[
    (
        "tests/tcsload.rs",
        "one test in a binary of its own, so no other thread forks while \
         its stand-in tcsload is written",
    ),
    (
        "tests/fixed_programs.rs",
        "this check, which names what it looks for",
    ),
];

/// Every Rust file under a directory, in name order.
///
/// # Arguments
///
/// * `dir`   - The directory.
/// * `found` - Where the files are added.
///
/// # Panics
///
/// Where a directory cannot be read.
fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|entry| entry.expect("an entry"))
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        // Not followed through links, so that nothing is visited twice or
        // for ever.
        let kind = entry.file_type().expect("its type");
        if kind.is_dir() {
            rust_files(&path, found);
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "rs")
        {
            found.push(path);
        }
    }
}

/// No file of this crate's sources or tests but those excepted makes a
/// file executable: none writes a program to run.
#[test]
fn no_test_makes_a_program_it_wrote_executable() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    rust_files(&root.join("tests"), &mut files);

    let mut found = Vec::new();
    for file in &files {
        let shown = file.strip_prefix(root).expect("under the crate");
        if EXCEPTED.iter().any(|(name, _)| shown == Path::new(name)) {
            continue;
        }
        let text = std::fs::read_to_string(file).expect("readable");
        for (number, line) in text.lines().enumerate() {
            if ["0o755", "0o775", "0o777", "0o700"]
                .iter()
                .any(|mode| line.contains(mode))
            {
                found.push(format!(
                    "{}:{}: {}",
                    shown.display(),
                    number + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        found.is_empty(),
        "these make a file executable, which a test that then runs it may \
         find busy: put the program in tests/programs and name it with \
         crate::test_program, linking to it where it needs a name or a \
         place of its own:\n{}",
        found.join("\n")
    );
}
