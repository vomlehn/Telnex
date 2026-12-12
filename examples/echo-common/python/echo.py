"""What the echo examples' Python programs share: the text each part of a
configuration is echoed as, in YAML and in XML, and the check that the
echo matches the file. The Python form of ``../echo.rs``, which says what
the echo holds and in what layout; every language's echo of a file is the
same, byte for byte.

Each part is echoed at the left margin, and the part that holds it indents
it. A language is ``"yaml"`` or ``"xml"``, as
:func:`tcsprotocol.handler.parse` names them.
"""

import sys
from typing import List, NamedTuple, Optional, Sequence, Tuple

from tcsprotocol.handler import Refused, is_record_list

#: The indentation of one level of YAML.
YAML_INDENT = 2

#: The indentation of one level of XML.
XML_INDENT = 4

#: The XML declaration that starts an XML echo: the reader does not keep
#: the input's.
DECLARATION = '<?xml version="1.0" encoding="UTF-8"?>'

#: The word a node's name is written under, by its section.
NODE_WORDS = {"gateways": "gateway", "vehicle": "compute",
              "devices": "device"}


class Part(NamedTuple):
    """The maker and part a hardware node is written under, and the
    datasheet the part's entry gives."""

    #: The maker's name: ``ti``, or ``unknown``.
    manufacturer: str
    #: The part number: ``ina226``, or ``unk-1``.
    part: str
    #: The datasheet's address, or None.
    datasheet: Optional[str]


class Echoed(NamedTuple):
    """A node echoed, with the maker and part it is written under, which
    its type's echo writes once for every run of nodes under one part."""

    #: Its maker and part, for a hardware node; else None.
    part: Optional[Part]
    #: Its echo, at the left margin.
    text: str


def indent(text, spaces):
    """Indents every line of a text but the empty ones.

    Args:
        text:   The text, each line ending in a newline.
        spaces: How many spaces to put before each line.

    Returns:
        The text, indented.
    """
    return "".join(line if line == "\n" else " " * spaces + line
                   for line in text.splitlines(keepends=True))


def quoted(value):
    """Writes a YAML value in double quotes.

    Args:
        value: The value.

    Returns:
        It, quoted, with ``\\``, ``"``, a newline and a tab escaped.
    """
    escapes = {"\\": "\\\\", '"': '\\"', "\n": "\\n", "\t": "\\t"}
    return '"' + "".join(escapes.get(c, c) for c in value) + '"'


def escaped(text, attribute=False):
    """Escapes text for XML.

    Args:
        text:      The text.
        attribute: Whether it is an attribute's value, which escapes
                   ``"`` too.

    Returns:
        The text, escaped.
    """
    text = text.replace("&", "&amp;").replace("<", "&lt;")
    text = text.replace(">", "&gt;")
    return text.replace('"', "&quot;") if attribute else text


def element(name, text):
    """Writes an XML element that holds only text, on a line of its own.

    Args:
        name: The element's name.
        text: Its text.

    Returns:
        The element.
    """
    return f"<{name}>{escaped(text)}</{name}>\n"


def holding(start, name, inner):
    """Writes an XML element that holds other elements.

    Args:
        start: The start tag's insides: the name, and any attributes.
        name:  The name, for the end tag.
        inner: What it holds, at the left margin; ``""`` makes ``<a/>``.

    Returns:
        The element.
    """
    if not inner:
        return f"<{start}/>\n"
    return f"<{start}>\n{indent(inner, XML_INDENT)}</{name}>\n"


def names(listed):
    """Writes a YAML sequence of names in brackets.

    Args:
        listed: The names.

    Returns:
        ``[a, b]``.
    """
    return "[" + ", ".join(listed) + "]"


def as_list(language, name, entries):
    """Writes entries under a name: a YAML key with them under it, or an
    XML element holding them.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        name:     The name.
        entries:  Each entry, echoed.

    Returns:
        The list.
    """
    inner = "".join(entries)
    if language == "yaml":
        return f"{name}:\n{indent(inner, YAML_INDENT)}"
    return holding(name, name, inner)


def terminal(language, word, listed):
    """Writes the names under one terminal: a YAML key and its sequence,
    left out where there are none, or an XML element for each.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        word:     The terminal: ``world-in`` and so on.
        listed:   The names.

    Returns:
        The echo.
    """
    if language == "yaml":
        return f"{word}: {names(listed)}\n" if listed else ""
    return "".join(element(word, name) for name in listed)


def include(language, subdiagram, path):
    """Echoes an entry of ``include``.

    Args:
        language:   ``"yaml"`` or ``"xml"``.
        subdiagram: The subdiagram's name.
        path:       The file it is read from.

    Returns:
        The echo.
    """
    if language == "yaml":
        return (f"- {{ subdiagram: {quoted(subdiagram)}, "
                f"path: {quoted(path)} }}\n")
    return (f'<include name="{escaped(subdiagram, True)}" '
            f'path="{escaped(path, True)}"/>\n')


def exports(language, world_in, world_out, moc_in, moc_out):
    """Echoes the ``exports`` section.

    Args:
        language:  ``"yaml"`` or ``"xml"``.
        world_in:  The names under ``world-in``.
        world_out: Under ``world-out``.
        moc_in:    Under ``moc-in``.
        moc_out:   Under ``moc-out``.

    Returns:
        The echo.
    """
    inner = (terminal(language, "world-in", world_in)
             + terminal(language, "world-out", world_out)
             + terminal(language, "moc-in", moc_in)
             + terminal(language, "moc-out", moc_out))
    return as_list(language, "exports", [inner])


def setting(language, key, value):
    """Echoes an entry of the ``tcspecial`` section.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        key:      Its name.
        value:    Its value, or its names and values: a dict, or a list of
                  pairs.

    Returns:
        The echo.
    """
    if isinstance(value, str):
        if language == "yaml":
            return f"{key}: {quoted(value)}\n"
        return element(key, value)
    pairs = sorted(dict(value).items())
    if language == "yaml":
        inner = [f"{name}: {quoted(v)}\n" for name, v in pairs]
    else:
        inner = [element(name, v) for name, v in pairs]
    return as_list(language, key, inner)


def group(language, name, interval):
    """Echoes an entry of ``device_groups``.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        name:     The group's name.
        interval: Its interval, as written.

    Returns:
        The echo.
    """
    if language == "yaml":
        return (f"- name: {quoted(name)}\n"
                f"  polling_interval: {quoted(interval)}\n")
    return holding("device_groups", "device_groups",
                   element("name", name)
                   + element("polling_interval", interval))


def fields(record):
    """Takes a record, as a node holds it, apart into its fields.

    Args:
        record: The record's text: ``register=0x00 bytes=2``.

    Returns:
        Each field's name and value, in the order written.
    """
    return [tuple(pair.split("=", 1)) if "=" in pair else (pair, "")
            for pair in record.split()]


def record_list(language, key, records):
    """Echoes a record list: ``setup``, each record with its fields.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        key:      The attribute.
        records:  Each record, as a node holds it.

    Returns:
        The echo.
    """
    if language == "yaml":
        out = f"{key}:\n"
        for record in records:
            each = ", ".join(f"{name}: {quoted(value)}"
                             for name, value in fields(record))
            out += f"  - {{ {each} }}\n"
        return out
    return "".join(
        holding(key, key, "".join(element(name, value)
                                  for name, value in fields(record)))
        for record in records)


def node(language, section, name, group_name, attributes, listed,
         links):
    """Echoes a node at the left margin; its maker and part are its
    type's to write.

    Args:
        language:   ``"yaml"`` or ``"xml"``.
        section:    Its section: ``gateways``, ``vehicle`` or ``devices``.
        name:       Its name.
        group_name: Its group, or None.
        attributes: Its attributes and their values: pairs.
        listed:     Each list and its entries: pairs.
        links:      Its world-out, moc-out, world-in and moc-in names.

    Returns:
        The echo.
    """
    word = NODE_WORDS[section]
    named: List[Tuple[str, str]] = []
    pairs = list(attributes)
    if group_name is not None:
        pairs.append(("group", group_name))
    for key, value in pairs:
        named.append((key, f"{key}: {quoted(value)}\n" if language == "yaml"
                      else element(key, value)))
    for key, entries in listed:
        if is_record_list(key):
            text = record_list(language, key, entries)
        elif language == "yaml":
            text = f"{key}: [" + ", ".join(quoted(e) for e in entries) + "]\n"
        else:
            text = "".join(element(key, e) for e in entries)
        named.append((key, text))
    inner = "".join(text for _, text in
                    sorted(named, key=lambda pair: pair[0].encode()))
    for word_of, listed_names in zip(
            ("world-out", "moc-out", "world-in", "moc-in"), links):
        inner += terminal(language, word_of, listed_names)
    if language == "yaml":
        return f"- {word}: {name}\n{indent(inner, YAML_INDENT)}"
    return holding(f'{word} name="{escaped(name, True)}"', word, inner)


def typed(language, node_type, nodes: Sequence[Echoed]):
    """Echoes an entry of a node section: a type and its nodes, each run of
    nodes under one maker and part written under them once.

    Args:
        language:  ``"yaml"`` or ``"xml"``.
        node_type: The type.
        nodes:     Each node, echoed, in the order written.

    Returns:
        The echo.
    """
    inner = ""
    at = 0
    while at < len(nodes):
        part = nodes[at].part
        if part is None:
            inner += nodes[at].text
            at += 1
            continue
        run = ""
        if language == "yaml" and part.datasheet is not None:
            run += f"- datasheet: {quoted(part.datasheet)}\n"
        while at < len(nodes) and nodes[at].part == part:
            run += nodes[at].text
            at += 1
        if language == "yaml":
            inner += (f"- manufacturer {part.manufacturer}:\n"
                      + indent(f"- part {part.part}:\n"
                               + indent(run, 2 * YAML_INDENT),
                               2 * YAML_INDENT))
        else:
            datasheet = ("" if part.datasheet is None else
                         f' datasheet="{escaped(part.datasheet, True)}"')
            inner += holding(
                f'manufacturer name="{escaped(part.manufacturer, True)}"',
                "manufacturer",
                holding(f'part name="{escaped(part.part, True)}"{datasheet}',
                        "part", run))
    if language == "yaml":
        return f"- type {node_type}:\n{indent(inner, 2 * YAML_INDENT)}"
    return holding(f'type name="{escaped(node_type, True)}"', "type", inner)


def command(language, from_, sets):
    """Echoes an entry of ``commands``.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        from_:    The gateway node the command arrives on.
        sets:     What it sets: ``node.attribute``.

    Returns:
        The echo.
    """
    if language == "yaml":
        return f"- {{ from: {quoted(from_)}, sets: {quoted(sets)} }}\n"
    return holding("commands", "commands",
                   element("from", from_) + element("sets", sets))


def placed(language, name, x, y):
    """Echoes an entry of the editor's ``nodes``.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        name:     The node it is about.
        x:        Across.
        y:        Down.

    Returns:
        The echo.
    """
    if language == "yaml":
        return f"- {{ node: {quoted(name)}, x: {x}, y: {y} }}\n"
    return f'<node name="{escaped(name, True)}" x="{x}" y="{y}"/>\n'


def aside(language, name, concern):
    """Echoes an entry of the editor's ``set-aside``.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        name:     The node it is about.
        concern:  The concern set aside.

    Returns:
        The echo.
    """
    if language == "yaml":
        return f"- {{ node: {quoted(name)}, concern: {quoted(concern)} }}\n"
    return (f'<node name="{escaped(name, True)}" '
            f'concern="{escaped(concern, True)}"/>\n')


def editor(language, nodes, set_aside):
    """Echoes the editor's ``tcs-cfge`` section.

    Args:
        language:  ``"yaml"`` or ``"xml"``.
        nodes:     Each entry of ``nodes``, echoed.
        set_aside: Each entry of ``set-aside``, echoed.

    Returns:
        The echo.
    """
    inner = ""
    if nodes:
        inner += as_list(language, "nodes", nodes)
    if set_aside:
        inner += as_list(language, "set-aside", set_aside)
    return as_list(language, "tcs-cfge", [inner])


def file(language, *, description=None, include_=(), exports_=None,
         tcspecial=None, device_groups=(), gateways=(), vehicle=(),
         devices=(), commands=(), editor_=None, xml_schema_namespace=None,
         xml_schema_location=None):
    """Echoes the whole file, each section in the order a configuration
    lists them.

    Args:
        language:             ``"yaml"`` or ``"xml"``.
        description:          The description, or None.
        include_:             Each include, echoed.
        exports_:             The exports, echoed, or None.
        tcspecial:            Each entry of ``tcspecial``, its name and its
                              echo, or None where there is no section.
        device_groups:        Each device group, echoed.
        gateways:             Each type of ``gateways``, echoed.
        vehicle:              Each type of ``vehicle``, echoed.
        devices:              Each type of ``devices``, echoed.
        commands:             Each command binding, echoed.
        editor_:              The editor's section, echoed, or None.
        xml_schema_namespace: The XML's ``xmlns:xsi``, or None.
        xml_schema_location:  Its schema, or None.

    Returns:
        The echo.
    """
    sections = []
    if description is not None:
        sections.append(f"description: {quoted(description)}\n"
                        if language == "yaml"
                        else element("description", description))

    def each(name, entries):
        """Adds a section of entries: a YAML sequence under its name, or
        in XML each entry an element of its own.

        Args:
            name:    The section's name.
            entries: Each entry, echoed.
        """
        if entries:
            sections.append(as_list(language, name, entries)
                            if language == "yaml" else "".join(entries))

    each("include", include_)
    if exports_ is not None:
        sections.append(exports_)
    if tcspecial is not None:
        ordered = sorted(tcspecial, key=lambda pair: pair[0].encode())
        sections.append(as_list(language, "tcspecial",
                                [text for _, text in ordered]))
    each("device_groups", device_groups)
    for name, types in (("gateways", gateways), ("vehicle", vehicle),
                        ("devices", devices)):
        if types:
            sections.append(as_list(language, name, types))
    each("commands", commands)
    if editor_ is not None:
        sections.append(editor_)
    if language == "yaml":
        return "\n".join(sections)
    start = "configuration"
    for name, value in (("xmlns:xsi", xml_schema_namespace),
                        ("xsi:noNamespaceSchemaLocation",
                         xml_schema_location)):
        if value is not None:
            start += f'\n{" " * XML_INDENT}{name}="{escaped(value, True)}"'
    return (DECLARATION + "\n"
            + holding(start, "configuration", "".join(sections)))


def uncommented(language, text) -> List[Tuple[int, str]]:
    """Takes the comments out of a configuration's text, and every line
    that held nothing but comments: what the reader does not keep, and so
    what the echo cannot write. Each line kept keeps its number in the
    file, so that a difference is reported where it is in the file.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        text:     The text.

    Returns:
        The lines kept, each its number in the file, counted from one, and
        its text without its newline.
    """
    if language == "yaml":
        # A comment in the samples is a line of its own; one after a value
        # is left in, and so is a difference the check reports.
        return [(at + 1, line) for at, line in enumerate(text.split("\n"))
                if not line.lstrip().startswith("#")
                and not (at == text.count("\n") and line == "")]
    kept = []
    line = ""
    commented = False
    number = 1
    at = 0
    while at < len(text):
        if text.startswith("<!--", at):
            # A comment of several lines makes them one, which the line it
            # ends on finishes, and is numbered.
            end = text.find("-->", at + 4)
            after = len(text) if end < 0 else end + 3
            number += text.count("\n", at, after)
            at = after
            commented = True
            continue
        c = text[at]
        at += 1
        if c == "\n":
            if not (commented and not line.strip(" \t")):
                kept.append((number, line))
            line = ""
            commented = False
            number += 1
        else:
            line += c
    if line and not (commented and not line.strip(" \t")):
        kept.append((number, line))
    return kept


def first_difference(echo, kept, last):
    """Finds the first line an echo differs from its file on.

    Args:
        echo: The echo.
        kept: The file's lines, its comments taken out, as
              :func:`uncommented` gives them.
        last: How many lines the file has.

    Returns:
        The line of the file and the line of the echo, each counted from
        one, the file's one past its last where it has ended, and the
        file's line and the echo's, each empty where that one has ended;
        None where they are the same.
    """
    echoed = echo.split("\n")
    if echoed and echoed[-1] == "":
        echoed.pop()
    for at in range(max(len(echoed), len(kept))):
        a = echoed[at] if at < len(echoed) else None
        b = kept[at] if at < len(kept) else None
        if a is None or b is None or a != b[1]:
            return (last + 1 if b is None else b[0], at + 1,
                    "" if b is None else b[1], "" if a is None else a)
    return None


def main(program, echo):
    """Runs an echo example: reads the file the command line names, echoes
    it, writes the echo to standard output, and checks that it matches the
    file.

    Args:
        program: The program's name, for its messages.
        echo:    Reads a file's text in its language, and echoes it; it
                 raises :class:`tcsprotocol.handler.Refused` where the file
                 is refused.

    Returns:
        0 where the echo matches the file, and 1 otherwise, having said
        where they first differ or why the file could not be echoed.
    """
    if len(sys.argv) != 2:
        print(f"usage: {program} FILE.ytcs|FILE.xtcs\n"
              f"{program} needs the one configuration file to echo",
              file=sys.stderr)
        return 1
    path = sys.argv[1]
    if path.endswith(".ytcs"):
        language = "yaml"
    elif path.endswith(".xtcs"):
        language = "xml"
    else:
        print(f"{program}: {path}: a configuration file is named .ytcs, "
              f"for YAML, or .xtcs, for XML, and this is neither",
              file=sys.stderr)
        return 1
    try:
        with open(path, encoding="utf-8", newline="") as f:
            given = f.read()
    except OSError as e:
        print(f"{program}: {path} cannot be read: {e.strerror}: check the "
              f"path, and that the file may be read", file=sys.stderr)
        return 1
    try:
        echoed = echo(language, given)
    except Refused as e:
        print(f"{program}: {path}: {e}", file=sys.stderr)
        return 1
    sys.stdout.write(echoed)
    lines = given.count("\n") + (not given.endswith("\n") and given != "")
    differs = first_difference(echoed, uncommented(language, given), lines)
    if differs is None:
        return 0
    file_line, echo_line, file_text, echo_text = differs
    print(f"{program}: the echo of {path} first differs from it at line "
          f"{file_line} of the file, line {echo_line} of the echo:\n"
          f"  file: {file_text}\n"
          f"  echo: {echo_text}\n"
          f"The echo writes a file in one fixed layout, which "
          f"examples/echo-common/echo.rs describes, and leaves out its "
          f"comments: write the file in that layout for the two to match.",
          file=sys.stderr)
    return 1
