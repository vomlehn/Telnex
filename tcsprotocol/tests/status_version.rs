//! The status versions `make status-version` writes are whole: numbered
//! from 1 without a gap, each with the digest of its layout, the current
//! one the last, and each found by its number.

use tcsprotocol::status_version::StatusVersion;

#[test]
fn the_status_versions_are_numbered_from_one_and_the_last_is_current() {
    assert!(!StatusVersion::ALL.is_empty());
    assert_eq!(StatusVersion::ALL.len(), StatusVersion::DIGESTS.len());
    for (at, version) in StatusVersion::ALL.iter().enumerate() {
        assert_eq!(*version as u16 as usize, at + 1, "{version:?}");
        assert_eq!(StatusVersion::of(*version as u16), Some(*version));
    }
    assert_eq!(
        Some(&StatusVersion::CURRENT),
        StatusVersion::ALL.last(),
        "the current layout is the newest"
    );
    assert_eq!(StatusVersion::of(0), None, "there is no version 0");
    assert_eq!(
        StatusVersion::of(StatusVersion::CURRENT as u16 + 1),
        None,
        "nor one after the newest"
    );
    for digest in StatusVersion::DIGESTS {
        assert_eq!(digest.len(), 32, "{digest}");
        assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()), "{digest}");
    }
}

/// The list the versions are written from says the same as the code
/// written from it, so neither was edited without the other.
#[test]
fn the_list_and_the_code_agree() {
    let list = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/xtce/status-versions.txt"
    ))
    .expect("the list");
    let listed: Vec<(u16, &str)> = list
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let (number, digest) = line.split_once(' ').expect("two fields");
            (number.parse().expect("a number"), digest)
        })
        .collect();
    let coded: Vec<(u16, &str)> = StatusVersion::ALL
        .iter()
        .zip(StatusVersion::DIGESTS)
        .map(|(v, d)| (*v as u16, *d))
        .collect();
    assert_eq!(listed, coded, "run make -C tcsprotocol status-version");
}
