#!/usr/bin/env python3
"""Keeps the status version: the number naming the format of QUERY_STATUS's
answer, which QUERY_STATUS_VERSION answers with and a ground station reads
that answer by. See `make status-version` in tcsprotocol/.

The format is what tcs-xtce resolves the answer to: each field, in order,
with its type and its bits on the wire, and each of those types as
tcs-xtce resolves it alone -- encoding, byte order, and an enumeration's
values. Its SHA-256 is the format's digest. xtce/status-versions.txt lists the
digest of every format there has been, the first as version 1, and is only
ever added to: where the answer's digest is not the last listed, the next
version is added for it. A format that went back to an earlier one is a new
version all the same, since a station that knows only the later one must
not take it for that.

src/status_version.rs is then written from the list: an enum with a variant
for each version, and the current one.

Arguments: the tcs-xtce generator; the documents (link.xtce, types.xtce);
the list to read; the list to write; the Rust file to write. The two lists
are the same file but for `make generated-check`, which writes elsewhere
and compares, so that a check never adds to the list.
"""
import hashlib
import re
import subprocess
import sys

#: The answer whose format this versions.
ANSWER = "/TcsLink/QueryStatusAnswer"


def run(generator, documents, option):
    """Runs tcs-xtce for one of its reports.

    Args:
        generator: The tcs-xtce program.
        documents: The XTCE documents.
        option:    The report: --size-report or --dump-types.

    Returns:
        What it wrote.
    """
    return subprocess.run([generator, *documents, "-", option],
                          stdin=subprocess.DEVNULL, capture_output=True,
                          text=True, check=True).stdout


def fields(report):
    """Reads the answer's fields from tcs-xtce's size report.

    Args:
        report: The size report.

    Returns:
        (field, type, bits) for each field, in order.

    Raises:
        SystemExit: the report has no such answer, or none of its fields.
    """
    lines = report.splitlines()
    starts = [i for i, line in enumerate(lines)
              if line.startswith(ANSWER + " ")]
    if len(starts) != 1:
        sys.exit(f"status-version: tcs-xtce's size report has no {ANSWER}: "
                 "is QUERY_STATUS's answer still called QueryStatusAnswer "
                 "in xtce/link.xtce?")
    found = []
    # The header line, then a field a line until a line that is not one.
    for line in lines[starts[0] + 2:]:
        m = re.match(r"^  (\w+)(?: =)?\s+(/\S+)\s+(\d+)\s", line)
        if m is None:
            break
        found.append(m.groups())
    if not found:
        sys.exit(f"status-version: {ANSWER} has no fields in tcs-xtce's "
                 "size report")
    return found


def type_block(dump, key):
    """Finds one type in tcs-xtce's type dump.

    Args:
        dump: The type dump.
        key:  The type's key, such as /TcsLink/ErrorNumberType.

    Returns:
        The lines that state it.

    Raises:
        SystemExit: the dump does not have it.
    """
    lines = dump.splitlines()
    for i, line in enumerate(lines):
        if line.strip() == f'key: "{key}"':
            depth = len(line) - len(line.lstrip())
            block = [line.strip()]
            for after in lines[i + 1:]:
                indent = len(after) - len(after.lstrip())
                if after.strip() and indent < depth:
                    break
                block.append(after.rstrip())
            return block
    sys.exit(f"status-version: tcs-xtce's type dump has no {key}")


def digest(generator, documents):
    """Makes the digest of the answer's format.

    Args:
        generator: The tcs-xtce program.
        documents: The XTCE documents.

    Returns:
        64 lower-case hex digits.
    """
    said = fields(run(generator, documents, "--size-report"))
    dump = run(generator, documents, "--dump-types")
    text = ["fields"] + [" ".join(f) for f in said]
    for key in sorted({t for _, t, _ in said}):
        text += ["type " + key] + type_block(dump, key)
    return hashlib.sha256("\n".join(text).encode("utf-8")).hexdigest()


def read_list(path):
    """Reads the list of the versions there have been.

    Args:
        path: xtce/status-versions.txt.

    Returns:
        (version, digest) for each, in order, from version 1.

    Raises:
        SystemExit: a line is not a version and a digest, or the versions
            are not 1, 2, 3 and so on.
    """
    versions = []
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            if line.startswith("#") or not line.strip():
                continue
            m = re.fullmatch(r"(\d+) ([0-9a-f]{64})\n?", line)
            if m is None:
                sys.exit(f"{path}:{n}: \"{line.rstrip()}\" is not a version "
                         "and a digest, such as 1 "
                         "0123456789abcdef0123456789abcdef"
                         "0123456789abcdef0123456789abcdef")
            version = int(m.group(1))
            if version != len(versions) + 1:
                sys.exit(f"{path}:{n}: version {version} follows version "
                         f"{len(versions)}: the versions go 1, 2, 3 and so "
                         "on, and none is ever taken out")
            versions.append((version, m.group(2)))
    return versions


def write_list(path, versions, header):
    """Writes the list of the versions there have been.

    Args:
        path:     Where.
        versions: (version, digest) for each.
        header:   The comment lines the list was read with.
    """
    with open(path, "w", encoding="utf-8") as f:
        f.writelines(header)
        for version, said in versions:
            f.write(f"{version} {said}\n")


def rust(versions):
    """Writes src/status_version.rs.

    Args:
        versions: (version, digest) for each.

    Returns:
        The file's text.
    """
    out = [
        "// @generated by `make status-version` in tcsprotocol/, from",
        "// xtce/status-versions.txt: do not edit.",
        "",
        "/// A format of QUERY_STATUS's answer, by the number",
        "/// QUERY_STATUS_VERSION answers with: one for each format there has",
        "/// been, the first 1, added to whenever the answer's format changes.",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]",
        "#[repr(u16)]",
        "pub enum StatusVersion {",
    ]
    for version, said in versions:
        out.append("    /// The format whose digest is")
        out.append(f"    /// {said}.")
        out.append(f"    V{version} = {version},")
    out += [
        "}",
        "",
        "impl StatusVersion {",
        "    /// The format this build's QUERY_STATUS answers in.",
        f"    pub const CURRENT: StatusVersion = StatusVersion::V"
        f"{versions[-1][0]};",
        "",
        "    /// Every format there has been, oldest first.",
        "    pub const ALL: &'static [StatusVersion] = &[",
    ]
    out += [f"        StatusVersion::V{v}," for v, _ in versions]
    out += [
        "    ];",
        "",
        "    /// The digest of each format, as `make status-version` made it,",
        "    /// in the order of [`StatusVersion::ALL`].",
        "    pub const DIGESTS: &'static [&'static str] = &[",
    ]
    out += [f'        "{d}",' for _, d in versions]
    out += [
        "    ];",
        "",
        "    /// Finds the format a QUERY_STATUS_VERSION answer names.",
        "    ///",
        "    /// # Arguments",
        "    ///",
        "    /// * `number` - The number the answer gives.",
        "    ///",
        "    /// # Returns",
        "    ///",
        "    /// The format, or `None` for a number this build has not heard",
        "    /// of: a vehicle built after it.",
        "    pub fn of(number: u16) -> Option<StatusVersion> {",
        "        StatusVersion::ALL",
        "            .iter()",
        "            .copied()",
        "            .find(|v| *v as u16 == number)",
        "    }",
        "}",
    ]
    return "\n".join(out) + "\n"


def main():
    """Adds a version where the format has changed, and writes the Rust."""
    if len(sys.argv) != 7:
        sys.exit("usage: status-version.py TCS-XTCE LINK.XTCE TYPES.XTCE "
                 "LIST-IN LIST-OUT RUST-OUT")
    generator, link, types, list_in, list_out, rust_out = sys.argv[1:]
    with open(list_in, encoding="utf-8") as f:
        header = [line for line in f if line.startswith("#")]
    versions = read_list(list_in)
    now = digest(generator, [link, types])
    if not versions or versions[-1][1] != now:
        versions.append((len(versions) + 1, now))
    write_list(list_out, versions, header)
    with open(rust_out, "w", encoding="utf-8") as f:
        f.write(rust(versions))


if __name__ == "__main__":
    main()
