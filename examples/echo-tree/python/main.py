"""echo-tree, in Python: reads a whole configuration file into the tree
tcsprotocol makes of it, then echoes it by walking the tree, and checks
that the echo matches the file.

:func:`tcsprotocol.handler.parse` reads the file, YAML or XML, and gives a
:class:`tcsprotocol.handler.tree.File` holding everything it says. Nothing
is echoed while it reads; the walk afterwards echoes each part from the
tree, from the top down. ``../../echo-common/echo.rs`` says what each
part's echo holds, and what the echo cannot reproduce;
``../../echo-common/python/echo.py`` is its Python form.

usage: python3 main.py FILE.ytcs|FILE.xtcs
"""

import sys

import echo

from tcsprotocol import handler


def node(language, one):
    """Echoes a node from the tree.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        one:      The node: a :class:`tcsprotocol.handler.tree.Node`.

    Returns:
        An :class:`echo.Echoed`: the node's echo, and its maker and part.
    """
    part = None
    if one.manufacturer is not None:
        part = echo.Part(one.manufacturer, one.part, one.datasheet)
    return echo.Echoed(part, echo.node(
        language, one.section, one.name, one.group,
        list(one.attributes.items()), list(one.listed.items()),
        (one.world_out, one.moc_out, one.world_in, one.moc_in)))


def section(language, types):
    """Echoes each type of a node section from the tree.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        types:    Its types, each with its nodes.

    Returns:
        Each type's echo.
    """
    return [echo.typed(language, typed.node_type,
                       [node(language, one) for one in typed.nodes])
            for typed in types]


def walk(language, tree):
    """Echoes the whole tree.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        tree:     The tree: a :class:`tcsprotocol.handler.tree.File`.

    Returns:
        The echo.
    """
    tcspecial = None
    if tree.tcspecial is not None:
        tcspecial = [(key, echo.setting(language, key, value))
                     for key, value in tree.tcspecial.items()]
    exports = None
    if tree.exports is not None:
        e = tree.exports
        exports = echo.exports(language, e.world_in, e.world_out, e.moc_in,
                               e.moc_out)
    editor = None
    if tree.editor is not None:
        editor = echo.editor(
            language,
            [echo.placed(language, p.node, p.x, p.y)
             for p in tree.editor.nodes],
            [echo.aside(language, a.node, a.concern)
             for a in tree.editor.set_aside])
    return echo.file(
        language,
        description=tree.description,
        include_=[echo.include(language, i.subdiagram, i.path)
                  for i in tree.include],
        exports_=exports,
        tcspecial=tcspecial,
        device_groups=[echo.group(language, g.name, g.polling_interval)
                       for g in tree.device_groups],
        gateways=section(language, tree.gateways),
        vehicle=section(language, tree.vehicle),
        devices=section(language, tree.devices),
        commands=[echo.command(language, c.from_, c.sets)
                  for c in tree.commands],
        editor_=editor,
        xml_schema_namespace=tree.xml_schema_namespace,
        xml_schema_location=tree.xml_schema_location)


def echo_text(language, text):
    """Reads a file into the tree, then echoes it by walking the tree.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        text:     The file's text.

    Returns:
        The echo.

    Raises:
        tcsprotocol.handler.Refused: The file is refused, saying why and
            where.
    """
    return walk(language, handler.parse(text, language))


if __name__ == "__main__":
    sys.exit(echo.main("echo-tree", echo_text))
