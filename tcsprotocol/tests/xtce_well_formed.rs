//! Every XTCE document tcsprotocol ships is well-formed XML, as Yamcs, which
//! loads them as they are, holds them to be. tcs-xtce reads past some faults
//! Yamcs refuses -- a double hyphen in a comment among them -- so a document
//! tcs-xtce generates from cleanly can still stop a Yamcs instance from
//! starting.

use quick_xml::events::Event;
use quick_xml::Reader;
use std::path::{Path, PathBuf};

/// Says what is wrong with a document's XML, if anything.
///
/// # Arguments
///
/// * `path` - The document.
///
/// # Returns
///
/// `None` where it is well-formed, or the fault and where it is.
fn fault_in(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).expect("the document");
    let mut reader = Reader::from_str(&text);
    let config = reader.config_mut();
    config.check_comments = true;
    config.check_end_names = true;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => return None,
            Ok(_) => {}
            Err(why) => {
                let at = reader.error_position() as usize;
                let line = text[..at.min(text.len())].lines().count();
                return Some(format!(
                    "{}:{line}: {why}, in what begins on this line",
                    path.display()
                ));
            }
        }
    }
}

/// Every `.xtce` file in a directory.
///
/// # Arguments
///
/// * `dir` - The directory.
///
/// # Returns
///
/// Their paths, sorted.
fn documents(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("the directory")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|e| e == "xtce"))
        .collect();
    found.sort();
    found
}

#[test]
fn every_shipped_xtce_document_is_well_formed() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut checked = documents(&crate_dir.join("xtce"));
    checked.push(crate_dir.join("../python/tcsprotocol/yamcs.xtce"));
    assert!(checked.len() > 3, "{checked:?}");
    let faults: Vec<String> =
        checked.iter().filter_map(|p| fault_in(p)).collect();
    assert!(
        faults.is_empty(),
        "these XTCE documents are not well-formed XML, and Yamcs will refuse \
         them; fix each where it says:\n{}",
        faults.join("\n")
    );
}
