//! The character encodings TCS's YAML and XML files may be written in, how
//! each is found, and the text read from a file's bytes by it.
//!
//! Each language says what its readers must take. XML 1.0 requires every
//! processor to read UTF-8 and UTF-16 (section 4.3.3), and finds which a
//! document is from its first bytes and its declaration (Appendix F). YAML
//! 1.2 requires UTF-8, UTF-16 and UTF-32, found from the first bytes alone
//! (section 5.2). Every configuration, simulator file and node description
//! is read through [`read`], so that each is held to its language's rule
//! in one place, and an edited file is written back by [`encode`] in the
//! encoding it was read in.
//!
//! What XML allows beside those -- any other encoding its declaration
//! names -- is refused, naming the encoding and how to save the file
//! instead: XML lets a processor refuse an encoding it does not read, and
//! one rule for every TCS program is better than one for each library.
//! Two points follow tcs-xtce, which reads XTCE by the same rules: UTF-16
//! with no byte order mark is read only where the declaration names its
//! byte order, as `UTF-16LE` or `UTF-16BE` (XML says an entity in UTF-16
//! must begin with the mark, and those names are the ones that mean it has
//! none); and a byte order mark with a declaration of `UTF-16LE` or
//! `UTF-16BE` is refused, the mark and the name contradicting one another.
//!
//! UTF-16 is decoded by encoding_rs, through which quick-xml would decode
//! it too; UTF-32, which encoding_rs does not read, by the standard
//! library. Where the bytes are not text in the encoding found, the refusal
//! gives the line and column, counted in characters as every other
//! complaint about a file is.

use std::fmt;
use std::path::Path;

use encoding_rs::{DecoderResult, UTF_16BE, UTF_16LE};

use crate::format::ConfigFormat;
use crate::{TcsError, TcsResult};

/// The order of the bytes of a unit wider than one byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteOrder {
    /// The most significant byte first.
    Big,
    /// The least significant byte first.
    Little,
}

/// The encoding a file was read in, as it is written back: the encoding
/// itself, and whether the file began with a byte order mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8, and whether a byte order mark came first.
    Utf8 {
        /// Whether the file began with the mark, EF BB BF.
        bom: bool,
    },
    /// UTF-16, in the byte order it had.
    Utf16 {
        /// The order of each unit's two bytes.
        order: ByteOrder,
        /// Whether the file began with a byte order mark.
        bom: bool,
    },
    /// UTF-32, in the byte order it had: YAML only.
    Utf32 {
        /// The order of each unit's four bytes.
        order: ByteOrder,
        /// Whether the file began with a byte order mark.
        bom: bool,
    },
}

impl Encoding {
    /// The encoding of every file TCS writes itself: UTF-8 with no mark.
    pub const UTF8: Encoding = Encoding::Utf8 { bom: false };

    /// Names the encoding as a person or a declaration would.
    ///
    /// # Returns
    ///
    /// `UTF-8`, `UTF-16LE`, `UTF-16BE`, `UTF-32LE` or `UTF-32BE`.
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Utf8 { .. } => "UTF-8",
            Encoding::Utf16 {
                order: ByteOrder::Little,
                ..
            } => "UTF-16LE",
            Encoding::Utf16 {
                order: ByteOrder::Big,
                ..
            } => "UTF-16BE",
            Encoding::Utf32 {
                order: ByteOrder::Little,
                ..
            } => "UTF-32LE",
            Encoding::Utf32 {
                order: ByteOrder::Big,
                ..
            } => "UTF-32BE",
        }
    }
}

/// A file's text, and the encoding it was found in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The text, without the byte order mark.
    pub text: String,
    /// The encoding the bytes were in, by which the text is written back.
    pub encoding: Encoding,
}

/// Bytes that are not text in the encoding their file was found to be in,
/// or an encoding TCS does not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodingError {
    /// The line it was found on, from 1.
    pub line: usize,
    /// The column, from 1, counted in characters.
    pub column: usize,
    /// What is wrong, and how to put it right.
    pub why: String,
}

impl fmt::Display for EncodingError {
    /// Writes the error as `line L, column C: why`.
    ///
    /// # Arguments
    ///
    /// * `f` - Where it is written.
    ///
    /// # Returns
    ///
    /// What writing it gave.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.why
        )
    }
}

impl std::error::Error for EncodingError {}

/// Reads a YAML or XML file and decodes it by its language's rule.
///
/// # Arguments
///
/// * `path`   - The file.
/// * `format` - Its language, whose rule finds the encoding.
///
/// # Returns
///
/// Its text, and the encoding it was in.
///
/// # Errors
///
/// [`TcsError::Io`] where it cannot be read, and [`TcsError::Config`],
/// naming the line and the column, where its bytes are not text in an
/// encoding TCS reads. Neither names the file, which the caller does, as
/// it does for every other complaint about the file.
pub fn read(path: &Path, format: ConfigFormat) -> TcsResult<Decoded> {
    let bytes = tcsos::fs::read(path)?;
    decode(&bytes, format).map_err(|e| TcsError::Config(e.to_string()))
}

/// Reads a YAML or XML file's text, where the encoding it was in is not
/// wanted.
///
/// # Arguments
///
/// * `path`   - The file.
/// * `format` - Its language.
///
/// # Returns
///
/// Its text, without a byte order mark.
///
/// # Errors
///
/// As [`read`].
pub fn read_text(path: &Path, format: ConfigFormat) -> TcsResult<String> {
    read(path, format).map(|decoded| decoded.text)
}

/// Decodes a YAML or XML file's bytes by its language's rule.
///
/// # Arguments
///
/// * `bytes`  - The whole file.
/// * `format` - Its language.
///
/// # Returns
///
/// Its text, without a byte order mark, and the encoding it was in.
///
/// # Errors
///
/// Where the bytes are not text in the encoding found, or are in one TCS
/// does not read: where, and what to do.
pub fn decode(
    bytes: &[u8],
    format: ConfigFormat,
) -> Result<Decoded, EncodingError> {
    match format {
        ConfigFormat::Yaml => decode_yaml(bytes),
        ConfigFormat::Xml => decode_xml(bytes),
    }
}

/// Writes text in an encoding, its byte order mark first where it had one.
///
/// # Arguments
///
/// * `text`     - The text.
/// * `encoding` - The encoding, as [`decode`] found it.
///
/// # Returns
///
/// The bytes of the file.
pub fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 2 + 4);
    let mark = '\u{feff}';
    match encoding {
        Encoding::Utf8 { bom } => {
            if bom {
                out.extend_from_slice(UTF8_BOM);
            }
            out.extend_from_slice(text.as_bytes());
        }
        Encoding::Utf16 { order, bom } => {
            // The mark is one unit in UTF-16, U+FEFF being in the first
            // plane.
            let units = bom
                .then_some(0xfeff_u16)
                .into_iter()
                .chain(text.encode_utf16());
            for unit in units {
                out.extend_from_slice(&match order {
                    ByteOrder::Big => unit.to_be_bytes(),
                    ByteOrder::Little => unit.to_le_bytes(),
                });
            }
        }
        Encoding::Utf32 { order, bom } => {
            let chars = bom.then_some(mark).into_iter().chain(text.chars());
            for c in chars {
                out.extend_from_slice(&match order {
                    ByteOrder::Big => u32::from(c).to_be_bytes(),
                    ByteOrder::Little => u32::from(c).to_le_bytes(),
                });
            }
        }
    }
    out
}

/// UTF-8's byte order mark.
const UTF8_BOM: &[u8] = &[0xef, 0xbb, 0xbf];

/// Finds a YAML file's encoding from its first bytes, as YAML 1.2's
/// section 5.2 does, and decodes it.
///
/// A byte order mark says the encoding; without one, the zero bytes around
/// the first character, which YAML requires to be ASCII where there is no
/// mark, say it; and anything else is UTF-8. The four-byte patterns are
/// looked at before the two-byte ones that begin them.
///
/// # Arguments
///
/// * `bytes` - The whole file.
///
/// # Returns
///
/// The text and its encoding.
///
/// # Errors
///
/// Where the bytes are not text in the encoding found.
fn decode_yaml(bytes: &[u8]) -> Result<Decoded, EncodingError> {
    use ByteOrder::{Big, Little};
    let (encoding, skip) = match bytes {
        [0, 0, 0xfe, 0xff, ..] => (
            Encoding::Utf32 {
                order: Big,
                bom: true,
            },
            4,
        ),
        [0, 0, 0, _, ..] => (
            Encoding::Utf32 {
                order: Big,
                bom: false,
            },
            0,
        ),
        [0xff, 0xfe, 0, 0, ..] => (
            Encoding::Utf32 {
                order: Little,
                bom: true,
            },
            4,
        ),
        [_, 0, 0, 0, ..] => (
            Encoding::Utf32 {
                order: Little,
                bom: false,
            },
            0,
        ),
        [0xfe, 0xff, ..] => (
            Encoding::Utf16 {
                order: Big,
                bom: true,
            },
            2,
        ),
        [0, _, ..] => (
            Encoding::Utf16 {
                order: Big,
                bom: false,
            },
            0,
        ),
        [0xff, 0xfe, ..] => (
            Encoding::Utf16 {
                order: Little,
                bom: true,
            },
            2,
        ),
        [_, 0, ..] => (
            Encoding::Utf16 {
                order: Little,
                bom: false,
            },
            0,
        ),
        [0xef, 0xbb, 0xbf, ..] => (Encoding::Utf8 { bom: true }, 3),
        _ => (Encoding::UTF8, 0),
    };
    let text = decode_as(&bytes[skip..], encoding, YAML_SAVE)?;
    Ok(Decoded { text, encoding })
}

/// How to save a YAML file TCS can read, for the end of a refusal.
const YAML_SAVE: &str = "save the file as UTF-8, UTF-16 or UTF-32";

/// How to save an XML file TCS can read, for the end of a refusal.
const XML_SAVE: &str =
    "save the file as UTF-8, or as UTF-16 with a byte order mark";

/// Finds an XML file's encoding as XML 1.0's Appendix F does, from its
/// byte order mark or the bytes of its declaration's `<?`, decodes it, and
/// holds its declaration to the bytes.
///
/// # Arguments
///
/// * `bytes` - The whole file.
///
/// # Returns
///
/// The text and its encoding.
///
/// # Errors
///
/// UTF-32 and every encoding but UTF-8 and UTF-16; UTF-16 with neither a
/// byte order mark nor a declaration naming its byte order; a declaration
/// that names another encoding than the bytes are in; and bytes that are
/// not text in the encoding found.
fn decode_xml(bytes: &[u8]) -> Result<Decoded, EncodingError> {
    use quick_xml::encoding::{detect_encoding, DetectedEncoding};
    use ByteOrder::{Big, Little};

    // UTF-32 (UCS-4 in XML's words), which Appendix F finds and XML does not
    // require a processor to read; before UTF-16's mark, which FF FE 00 00
    // begins with.
    if matches!(
        bytes,
        [0, 0, 0xfe, 0xff, ..]
            | [0xff, 0xfe, 0, 0, ..]
            | [0, 0, 0, b'<', ..]
            | [b'<', 0, 0, 0, ..]
    ) {
        return Err(at_start(format!(
            "this is UTF-32, which TCS does not read as XML: {XML_SAVE}"
        )));
    }
    let (encoding, skip) = match detect_encoding(bytes) {
        Some(DetectedEncoding::Utf16BeBom) => (
            Encoding::Utf16 {
                order: Big,
                bom: true,
            },
            2,
        ),
        Some(DetectedEncoding::Utf16LeBom) => (
            Encoding::Utf16 {
                order: Little,
                bom: true,
            },
            2,
        ),
        Some(DetectedEncoding::Utf16BeLike) => (
            Encoding::Utf16 {
                order: Big,
                bom: false,
            },
            0,
        ),
        Some(DetectedEncoding::Utf16LeLike) => (
            Encoding::Utf16 {
                order: Little,
                bom: false,
            },
            0,
        ),
        Some(DetectedEncoding::Utf8Bom) => (Encoding::Utf8 { bom: true }, 3),
        Some(DetectedEncoding::AsciiCompatible) | None => {
            // A zero byte among the first two is UTF-16 with neither a mark
            // nor a declaration, which XML does not allow; read as UTF-8 it
            // would be a string of characters XML forbids, said as such.
            if matches!(bytes, [0, _, ..] | [_, 0, ..]) {
                return Err(at_start(format!(
                    "this looks like UTF-16 with neither a byte order mark \
                     nor an XML declaration saying so, which XML does not \
                     allow: {XML_SAVE}"
                )));
            }
            (Encoding::UTF8, 0)
        }
    };
    let text = decode_as(&bytes[skip..], encoding, XML_SAVE)?;
    check_declaration(&text, encoding)?;
    Ok(Decoded { text, encoding })
}

/// Holds an XML file's declaration to the encoding its bytes are in.
///
/// # Arguments
///
/// * `text`     - The decoded text.
/// * `encoding` - The encoding the bytes were found in.
///
/// # Errors
///
/// A declaration naming an encoding TCS does not read, or another than the
/// bytes are in; UTF-16 with no byte order mark and no declaration of its
/// byte order; and a byte order mark with a name meaning there is none.
fn check_declaration(
    text: &str,
    encoding: Encoding,
) -> Result<(), EncodingError> {
    let declared = declared_encoding(text);
    let said = declared.as_deref().map(str::to_ascii_uppercase);
    let fault = match (said.as_deref(), encoding) {
        (None | Some("UTF-8"), Encoding::Utf8 { .. }) => None,
        (None | Some("UTF-16"), Encoding::Utf16 { bom: true, .. }) => None,
        (Some("UTF-16LE"), Encoding::Utf16 { bom: true, .. })
        | (Some("UTF-16BE"), Encoding::Utf16 { bom: true, .. }) => {
            Some(format!(
                "the file begins with a byte order mark, and its XML \
                 declaration says encoding=\"{}\", a name that means the file \
                 has none: declare encoding=\"UTF-16\", or save the file \
                 without the mark",
                declared.as_deref().unwrap_or_default()
            ))
        }
        (
            Some("UTF-16LE"),
            Encoding::Utf16 {
                order: ByteOrder::Little,
                bom: false,
            },
        )
        | (
            Some("UTF-16BE"),
            Encoding::Utf16 {
                order: ByteOrder::Big,
                bom: false,
            },
        ) => None,
        (None | Some("UTF-16"), Encoding::Utf16 { bom: false, .. }) => {
            Some(format!(
                "the file is {} with no byte order mark, which XML allows only \
                 where the XML declaration names the byte order: declare \
                 encoding=\"{}\", or save the file with a byte order mark",
                encoding.name(),
                encoding.name()
            ))
        }
        (Some("UTF-8" | "UTF-16" | "UTF-16LE" | "UTF-16BE"), _) => {
            Some(format!(
                "the XML declaration says encoding=\"{}\", but the file is \
                 written in {}: change the declaration to say {}, or save \
                 the file in the encoding it names",
                declared.as_deref().unwrap_or_default(),
                encoding.name(),
                match encoding {
                    Encoding::Utf16 { bom: true, .. } => "UTF-16",
                    _ => encoding.name(),
                }
            ))
        }
        (Some(_), _) => Some(format!(
            "the XML declaration says encoding=\"{}\", which TCS does not \
             read: TCS reads XML in UTF-8 and UTF-16, so {XML_SAVE} and \
             declare that",
            declared.as_deref().unwrap_or_default()
        )),
        // A file that is neither UTF-8 nor UTF-16 never comes this far.
        (None, Encoding::Utf32 { .. }) => None,
    };
    match fault {
        Some(why) => Err(at_start(why)),
        None => Ok(()),
    }
}

/// Finds the encoding an XML declaration names.
///
/// # Arguments
///
/// * `text` - The decoded text.
///
/// # Returns
///
/// The name, as written; `None` where there is no declaration or it names
/// none, or it is not one quick-xml can read, which the parser then says.
fn declared_encoding(text: &str) -> Option<String> {
    use quick_xml::events::Event;
    if !text.starts_with("<?xml") {
        return None;
    }
    let mut reader = quick_xml::Reader::from_str(text);
    match reader.read_event() {
        Ok(Event::Decl(decl)) => decl
            .encoding()
            .and_then(Result::ok)
            .map(|name| name.into_owned()),
        _ => None,
    }
}

/// An error at the start of the file, where what is wrong is the file's
/// encoding as a whole.
///
/// # Arguments
///
/// * `why` - What is wrong, and what to do.
///
/// # Returns
///
/// The error, at line 1, column 1.
fn at_start(why: String) -> EncodingError {
    EncodingError {
        line: 1,
        column: 1,
        why,
    }
}

/// Decodes bytes in an encoding, the byte order mark already taken off.
///
/// # Arguments
///
/// * `bytes`    - The bytes after the mark.
/// * `encoding` - Their encoding.
/// * `save`     - How to save a file TCS can read, for the end of a
///                refusal.
///
/// # Returns
///
/// The text.
///
/// # Errors
///
/// Where the bytes stop being text in the encoding, and why.
fn decode_as(
    bytes: &[u8],
    encoding: Encoding,
    save: &str,
) -> Result<String, EncodingError> {
    match encoding {
        Encoding::Utf8 { .. } => match std::str::from_utf8(bytes) {
            Ok(text) => Ok(text.to_string()),
            Err(e) => Err(stopped(
                &String::from_utf8_lossy(&bytes[..e.valid_up_to()]),
                format!(
                    "these bytes are no character in UTF-8, the encoding \
                     the file's first bytes say it is in: {save}"
                ),
            )),
        },
        Encoding::Utf16 { order, .. } => decode_utf16(bytes, order, save),
        Encoding::Utf32 { order, .. } => decode_utf32(bytes, order, save),
    }
}

/// Decodes UTF-16 with encoding_rs, finding where it stops being UTF-16.
///
/// # Arguments
///
/// * `bytes` - The bytes after the mark.
/// * `order` - Their byte order.
/// * `save`  - How to save a file TCS can read.
///
/// # Returns
///
/// The text.
///
/// # Errors
///
/// An odd number of bytes, or half of a surrogate pair alone: where.
fn decode_utf16(
    bytes: &[u8],
    order: ByteOrder,
    save: &str,
) -> Result<String, EncodingError> {
    let mut decoder = match order {
        ByteOrder::Big => UTF_16BE,
        ByteOrder::Little => UTF_16LE,
    }
    .new_decoder_without_bom_handling();
    let room = decoder
        .max_utf8_buffer_length_without_replacement(bytes.len())
        .unwrap_or(bytes.len() * 3);
    let mut text = String::with_capacity(room);
    let (result, _read) =
        decoder.decode_to_string_without_replacement(bytes, &mut text, true);
    match result {
        DecoderResult::InputEmpty => Ok(text),
        DecoderResult::Malformed(..)
            if bytes.len() % 2 == 1 && {
                // The odd byte is the last, and everything before it decoded.
                let whole = &bytes[..bytes.len() - 1];
                let mut again = String::with_capacity(room);
                let mut decoder = match order {
                    ByteOrder::Big => UTF_16BE,
                    ByteOrder::Little => UTF_16LE,
                }
                .new_decoder_without_bom_handling();
                matches!(
                    decoder
                        .decode_to_string_without_replacement(
                            whole, &mut again, true
                        )
                        .0,
                    DecoderResult::InputEmpty
                )
            } =>
        {
            Err(stopped(
                &text,
                format!(
                    "the file ends half way through a character: UTF-16 \
                     has two bytes to each unit, and this file has an odd \
                     number of bytes. It may have been cut short: {save}"
                ),
            ))
        }
        DecoderResult::Malformed(..) => Err(stopped(
            &text,
            format!(
                "half of a UTF-16 surrogate pair stands alone here, which \
                 is no character: {save}"
            ),
        )),
        // The room was made for the whole of it.
        DecoderResult::OutputFull => Err(stopped(
            &text,
            "the file could not be decoded whole".to_string(),
        )),
    }
}

/// Decodes UTF-32, which encoding_rs does not read, with the standard
/// library.
///
/// # Arguments
///
/// * `bytes` - The bytes after the mark.
/// * `order` - Their byte order.
/// * `save`  - How to save a file TCS can read.
///
/// # Returns
///
/// The text.
///
/// # Errors
///
/// A number of bytes that is not a multiple of four, or a unit that is no
/// character: where.
fn decode_utf32(
    bytes: &[u8],
    order: ByteOrder,
    save: &str,
) -> Result<String, EncodingError> {
    let mut text = String::with_capacity(bytes.len() / 4);
    let (units, left) = bytes.as_chunks::<4>();
    let left = left.len();
    for &unit in units {
        let value = match order {
            ByteOrder::Big => u32::from_be_bytes(unit),
            ByteOrder::Little => u32::from_le_bytes(unit),
        };
        match char::from_u32(value) {
            Some(c) => text.push(c),
            None => {
                return Err(stopped(
                    &text,
                    format!(
                        "the four bytes here, {value:#x}, are no character \
                         in UTF-32: {save}"
                    ),
                ))
            }
        }
    }
    if left != 0 {
        return Err(stopped(
            &text,
            format!(
                "the file ends part way through a character: UTF-32 has four \
                 bytes to each, and this file's length is not a multiple of \
                 four. It may have been cut short: {save}"
            ),
        ));
    }
    Ok(text)
}

/// An error where the decoding stopped: just after the text it had made.
///
/// # Arguments
///
/// * `before` - The text decoded before the fault.
/// * `why`    - What is wrong, and what to do.
///
/// # Returns
///
/// The error, at the line and column the next character would have had.
fn stopped(before: &str, why: String) -> EncodingError {
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .map_or(0, |last| last.chars().count())
        + 1;
    EncodingError { line, column, why }
}

#[cfg(test)]
mod tests;
