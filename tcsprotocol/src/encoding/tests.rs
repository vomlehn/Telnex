//! The encodings a file is found in, what is refused, and the encoding it
//! is written back in.

use super::*;

/// A text every test writes: a non-ASCII character, and a character
/// outside the Basic Multilingual Plane, which UTF-16 writes as a
/// surrogate pair, on a second line.
const TEXT: &str = "name: \u{e9}t\u{e9}\nemoji: \u{1f680}\n";

/// The XML every XML test writes, its declaration naming `declared`.
///
/// # Arguments
///
/// * `declared` - The encoding the declaration names, or none.
///
/// # Returns
///
/// The document's text.
fn xml(declared: Option<&str>) -> String {
    let decl = declared.map_or(String::new(), |name| {
        format!("<?xml version=\"1.0\" encoding=\"{name}\"?>\n")
    });
    format!("{decl}<a>\u{e9}t\u{e9} \u{1f680}</a>\n")
}

/// Every encoding YAML allows is found from its first bytes, with and
/// without a mark, and read; and written back as it was read.
#[test]
fn yaml_is_read_in_every_encoding_yaml_allows() {
    use ByteOrder::{Big, Little};
    for encoding in [
        Encoding::Utf8 { bom: false },
        Encoding::Utf8 { bom: true },
        Encoding::Utf16 {
            order: Big,
            bom: true,
        },
        Encoding::Utf16 {
            order: Big,
            bom: false,
        },
        Encoding::Utf16 {
            order: Little,
            bom: true,
        },
        Encoding::Utf16 {
            order: Little,
            bom: false,
        },
        Encoding::Utf32 {
            order: Big,
            bom: true,
        },
        Encoding::Utf32 {
            order: Big,
            bom: false,
        },
        Encoding::Utf32 {
            order: Little,
            bom: true,
        },
        Encoding::Utf32 {
            order: Little,
            bom: false,
        },
    ] {
        let bytes = encode(TEXT, encoding);
        let decoded = decode(&bytes, ConfigFormat::Yaml)
            .unwrap_or_else(|e| panic!("{encoding:?}: {e}"));
        assert_eq!(decoded.text, TEXT, "{encoding:?}");
        assert_eq!(decoded.encoding, encoding);
        assert_eq!(encode(&decoded.text, decoded.encoding), bytes);
    }
}

/// XML is read in UTF-8, with or without a mark, and in UTF-16 with a mark
/// or with a declaration naming its byte order.
#[test]
fn xml_is_read_in_utf8_and_utf16() {
    use ByteOrder::{Big, Little};
    for (encoding, declared) in [
        (Encoding::Utf8 { bom: false }, None),
        (Encoding::Utf8 { bom: false }, Some("UTF-8")),
        (Encoding::Utf8 { bom: false }, Some("utf-8")),
        (Encoding::Utf8 { bom: true }, Some("UTF-8")),
        (
            Encoding::Utf16 {
                order: Big,
                bom: true,
            },
            Some("UTF-16"),
        ),
        (
            Encoding::Utf16 {
                order: Little,
                bom: true,
            },
            Some("UTF-16"),
        ),
        (
            Encoding::Utf16 {
                order: Little,
                bom: true,
            },
            None,
        ),
        (
            Encoding::Utf16 {
                order: Big,
                bom: false,
            },
            Some("UTF-16BE"),
        ),
        (
            Encoding::Utf16 {
                order: Little,
                bom: false,
            },
            Some("UTF-16LE"),
        ),
    ] {
        let text = xml(declared);
        let bytes = encode(&text, encoding);
        let decoded = decode(&bytes, ConfigFormat::Xml)
            .unwrap_or_else(|e| panic!("{encoding:?} {declared:?}: {e}"));
        assert_eq!(decoded.text, text);
        assert_eq!(decoded.encoding, encoding);
        assert_eq!(encode(&decoded.text, decoded.encoding), bytes);
    }
}

/// Each refusal of an XML file's encoding says what to do.
#[test]
fn xml_refuses_what_it_does_not_read() {
    use ByteOrder::{Big, Little};
    for (encoding, declared, says) in [
        // Another encoding.
        (Encoding::UTF8, Some("ISO-8859-1"), "does not read"),
        // A declaration the bytes contradict.
        (
            Encoding::UTF8,
            Some("UTF-16"),
            "but the file is written in UTF-8",
        ),
        (
            Encoding::Utf16 {
                order: Little,
                bom: true,
            },
            Some("UTF-8"),
            "but the file is written in UTF-16LE",
        ),
        (
            Encoding::Utf16 {
                order: Big,
                bom: false,
            },
            Some("UTF-16LE"),
            "but the file is written in UTF-16BE",
        ),
        // A mark with a name that means there is none.
        (
            Encoding::Utf16 {
                order: Little,
                bom: true,
            },
            Some("UTF-16LE"),
            "a name that means the file has none",
        ),
        // No mark, and no byte order declared.
        (
            Encoding::Utf16 {
                order: Big,
                bom: false,
            },
            Some("UTF-16"),
            "declare encoding=\"UTF-16BE\"",
        ),
        // UTF-32, which XML does not require.
        (
            Encoding::Utf32 {
                order: Big,
                bom: true,
            },
            Some("UTF-32"),
            "UTF-32",
        ),
        (
            Encoding::Utf32 {
                order: Little,
                bom: false,
            },
            Some("UTF-32"),
            "UTF-32",
        ),
    ] {
        let bytes = encode(&xml(declared), encoding);
        let refused = decode(&bytes, ConfigFormat::Xml)
            .expect_err(&format!("{encoding:?} {declared:?}"));
        assert!(refused.why.contains(says), "{refused}");
        assert_eq!((refused.line, refused.column), (1, 1), "{refused}");
    }

    // UTF-16 with neither a mark nor a declaration.
    let bytes = encode(
        &xml(None),
        Encoding::Utf16 {
            order: Little,
            bom: false,
        },
    );
    let refused = decode(&bytes, ConfigFormat::Xml).expect_err("no mark");
    assert!(
        refused.why.contains("neither a byte order mark"),
        "{refused}"
    );
}

/// Bytes that are no text in the encoding found are refused at the line
/// and column, counted in characters, where they are.
#[test]
fn bytes_that_are_no_text_are_refused_where_they_are() {
    use ByteOrder::{Big, Little};
    // Line 2, after "emoji: ", the eighth character.
    let at = (2, 8);
    let before = "name: \u{e9}t\u{e9}\nemoji: ";

    // UTF-8: a byte no character begins with.
    let mut bytes = before.as_bytes().to_vec();
    bytes.extend_from_slice(&[0xff, b'\n']);
    for format in [ConfigFormat::Yaml, ConfigFormat::Xml] {
        let refused = decode(&bytes, format).expect_err("not UTF-8");
        assert_eq!((refused.line, refused.column), at, "{refused}");
        assert!(refused.why.contains("UTF-8"), "{refused}");
    }

    // UTF-16: half a surrogate pair alone.
    let mut bytes = encode(
        before,
        Encoding::Utf16 {
            order: Little,
            bom: true,
        },
    );
    bytes.extend_from_slice(&0xd83du16.to_le_bytes());
    bytes.extend_from_slice(&u16::from(b'x').to_le_bytes());
    let refused = decode(&bytes, ConfigFormat::Yaml).expect_err("alone");
    assert_eq!((refused.line, refused.column), at, "{refused}");
    assert!(refused.why.contains("surrogate"), "{refused}");

    // UTF-16: an odd number of bytes.
    let mut bytes = encode(
        before,
        Encoding::Utf16 {
            order: Big,
            bom: true,
        },
    );
    bytes.push(0);
    let refused = decode(&bytes, ConfigFormat::Yaml).expect_err("odd");
    assert_eq!((refused.line, refused.column), at, "{refused}");
    assert!(refused.why.contains("odd number"), "{refused}");

    // UTF-32: a unit past the last character, and a length not a multiple
    // of four.
    let mut bytes = encode(
        before,
        Encoding::Utf32 {
            order: Big,
            bom: true,
        },
    );
    bytes.extend_from_slice(&0x0011_0000u32.to_be_bytes());
    let refused = decode(&bytes, ConfigFormat::Yaml).expect_err("too big");
    assert_eq!((refused.line, refused.column), at, "{refused}");
    assert!(refused.why.contains("no character"), "{refused}");
    let mut bytes = encode(
        before,
        Encoding::Utf32 {
            order: Big,
            bom: true,
        },
    );
    bytes.extend_from_slice(&[0, 0]);
    let refused = decode(&bytes, ConfigFormat::Yaml).expect_err("short");
    assert_eq!((refused.line, refused.column), at, "{refused}");
    assert!(refused.why.contains("multiple of four"), "{refused}");
}

/// An error names its line and column before what is wrong.
#[test]
fn an_error_says_where_first() {
    let refused = EncodingError {
        line: 3,
        column: 9,
        why: "wrong".to_string(),
    };
    assert_eq!(refused.to_string(), "line 3, column 9: wrong");
}

/// A shipped example's two spellings and simulator file, written in the
/// encodings each language allows, read by the programs' own readers as
/// what they say in UTF-8. Before, every reader took UTF-8 alone, and each
/// of these was refused.
#[test]
fn a_configuration_is_read_in_every_encoding_its_language_allows() {
    use crate::graph::Graph;
    use crate::SimConfigFile;
    use ByteOrder::{Big, Little};

    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
    let original = examples.join("minimal");
    let read = |name: &str| {
        tcsos::fs::read_to_string(original.join(name)).expect("the example")
    };
    let (yaml, xml, sim) = (
        read("minimal.ytcs"),
        read("minimal.xtcs"),
        read("minimal-sim.yaml"),
    );
    let said = |path: &Path| {
        let graph = Graph::load(path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        format!("{:?}", graph.nodes)
    };
    let expected = said(&original.join("minimal.ytcs"));
    let expected_sim = format!(
        "{:?}",
        SimConfigFile::load(original.join("minimal-sim.yaml")).expect("sim")
    );

    for encoding in [
        Encoding::Utf8 { bom: true },
        Encoding::Utf16 {
            order: Little,
            bom: true,
        },
        Encoding::Utf16 {
            order: Big,
            bom: false,
        },
        Encoding::Utf32 {
            order: Big,
            bom: true,
        },
        Encoding::Utf32 {
            order: Little,
            bom: false,
        },
    ] {
        // Beside the examples, as a worktree's copy is, so that the
        // schema it names and nothing else differs.
        let dir = tempfile::tempdir_in(&examples).expect("a directory");
        let path = dir.path().join("minimal.ytcs");
        tcsos::fs::write(&path, encode(&yaml, encoding)).expect("written");
        assert_eq!(said(&path), expected, "{encoding:?}");
        let sim_path = dir.path().join("minimal-sim.yaml");
        tcsos::fs::write(&sim_path, encode(&sim, encoding)).expect("written");
        let loaded = SimConfigFile::load(&sim_path)
            .unwrap_or_else(|e| panic!("{encoding:?}: {e}"));
        assert_eq!(format!("{loaded:?}"), expected_sim, "{encoding:?}");
    }

    for (encoding, declared) in [
        (Encoding::Utf8 { bom: true }, "UTF-8"),
        (
            Encoding::Utf16 {
                order: Big,
                bom: true,
            },
            "UTF-16",
        ),
        (
            Encoding::Utf16 {
                order: Little,
                bom: false,
            },
            "UTF-16LE",
        ),
    ] {
        let dir = tempfile::tempdir_in(&examples).expect("a directory");
        let path = dir.path().join("minimal.xtcs");
        let text = xml.replacen(
            "encoding=\"UTF-8\"",
            &format!("encoding=\"{declared}\""),
            1,
        );
        tcsos::fs::write(&path, encode(&text, encoding)).expect("written");
        assert_eq!(said(&path), expected, "{encoding:?}");
    }
}

/// A file whose bytes are no text is refused naming the file, the line
/// and the column, by the reader every program loads configurations with.
#[test]
fn a_configuration_that_is_no_text_is_refused_naming_its_file() {
    let dir = tempfile::tempdir().expect("a directory");
    let path = dir.path().join("broken.ytcs");
    tcsos::fs::write(&path, b"description: \"caf\xe9\"\n").expect("written");
    let refused = crate::graph::Graph::load(&path)
        .expect_err("Latin-1 is not UTF-8")
        .to_string();
    assert!(refused.contains(&path.display().to_string()), "{refused}");
    assert!(refused.contains("line 1, column 18"), "{refused}");
    assert!(refused.contains("UTF-8"), "{refused}");
}
