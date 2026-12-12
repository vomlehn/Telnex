"""echo-callbacks, in Python: echoes a configuration file from the
methods tcsprotocol calls on a handler for each part of it as it reads,
then checks that the echo matches the file.

:func:`tcsprotocol.handler.yaml.parse` and
:func:`tcsprotocol.handler.xml.parse` read a file from the inside out,
calling the handler's method for each part once the methods of the parts
inside it have been called: each node's before its type's, every section's
entries before the file's. Each method here echoes its part, taking the
echoes of the parts inside it, which the reader hands it; when the file's
method has run, its echo is the whole file's. No tree is made.
``../../echo-common/echo.rs`` says what each part's echo holds, and what
the echo cannot reproduce; ``../../echo-common/python/echo.py`` is its
Python form.

usage: python3 main.py FILE.ytcs|FILE.xtcs
"""

import sys

import echo
from tcsprotocol.handler import xml, yaml


def node_echo(language, parts):
    """Echoes a node from its parts, which the two languages' readers give
    with the same names.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        parts:    The node's parts.

    Returns:
        An :class:`echo.Echoed`: the node's echo, and its maker and part.
    """
    part = None
    if parts.manufacturer is not None:
        part = echo.Part(parts.manufacturer, parts.part, parts.datasheet)
    return echo.Echoed(part, echo.node(
        language, parts.section, parts.name, parts.group, parts.attributes,
        parts.listed,
        (parts.world_out, parts.moc_out, parts.world_in, parts.moc_in)))


class YamlEcho(yaml.Handler):
    """The handler that echoes a YAML file: each method returns its part's
    echo."""

    def include(self, parts):
        """Echoes an entry of ``include``.

        Args:
            parts: The entry.

        Returns:
            Its echo.
        """
        return echo.include("yaml", parts.subdiagram, parts.path)

    def exports(self, parts):
        """Echoes the ``exports`` section.

        Args:
            parts: The section.

        Returns:
            Its echo.
        """
        return echo.exports("yaml", parts.world_in, parts.world_out,
                            parts.moc_in, parts.moc_out)

    def setting(self, parts):
        """Echoes an entry of ``tcspecial``, kept with its name, by which
        the file's method puts the entries in order.

        Args:
            parts: The entry.

        Returns:
            Its name and its echo.
        """
        value = parts.value if parts.value is not None else parts.mapping
        return parts.key, echo.setting("yaml", parts.key, value)

    def group(self, parts):
        """Echoes an entry of ``device_groups``.

        Args:
            parts: The entry.

        Returns:
            Its echo.
        """
        return echo.group("yaml", parts.name, parts.polling_interval)

    def node(self, parts):
        """Echoes a node, keeping its maker and part for its type's method.

        Args:
            parts: The node.

        Returns:
            Its echo, and its maker and part.
        """
        return node_echo("yaml", parts)

    def typed(self, parts):
        """Echoes a type and the nodes the reader hands it.

        Args:
            parts: The type.

        Returns:
            Its echo.
        """
        return echo.typed("yaml", parts.node_type, parts.nodes)

    def command(self, parts):
        """Echoes an entry of ``commands``.

        Args:
            parts: The entry.

        Returns:
            Its echo.
        """
        return echo.command("yaml", parts.from_, parts.sets)

    def placed(self, parts):
        """Echoes an entry of the editor's ``nodes``.

        Args:
            parts: The entry.

        Returns:
            Its echo.
        """
        return echo.placed("yaml", parts.node, parts.x, parts.y)

    def aside(self, parts):
        """Echoes an entry of the editor's ``set-aside``.

        Args:
            parts: The entry.

        Returns:
            Its echo.
        """
        return echo.aside("yaml", parts.node, parts.concern)

    def editor(self, parts):
        """Echoes the editor's section from its entries' echoes.

        Args:
            parts: The section.

        Returns:
            Its echo.
        """
        return echo.editor("yaml", parts.nodes, parts.set_aside)

    def file(self, parts):
        """Echoes the whole file from its sections' echoes.

        Args:
            parts: The file.

        Returns:
            Its echo.
        """
        return echo.file(
            "yaml", description=parts.description, include_=parts.include,
            exports_=parts.exports, tcspecial=parts.tcspecial,
            device_groups=parts.device_groups, gateways=parts.gateways,
            vehicle=parts.vehicle, devices=parts.devices,
            commands=parts.commands, editor_=parts.editor)


class XmlEcho(xml.Handler):
    """The handler that echoes an XML file: each method returns its part's
    echo."""

    def include(self, parts):
        """Echoes an ``<include>``.

        Args:
            parts: The element.

        Returns:
            Its echo.
        """
        return echo.include("xml", parts.name, parts.path)

    def exports(self, parts):
        """Echoes ``<exports>``.

        Args:
            parts: The element.

        Returns:
            Its echo.
        """
        return echo.exports("xml", parts.world_in, parts.world_out,
                            parts.moc_in, parts.moc_out)

    def setting(self, parts):
        """Echoes an element of ``<tcspecial>``, kept with its name, by
        which the file's method puts the elements in order.

        Args:
            parts: The element.

        Returns:
            Its name and its echo.
        """
        value = parts.value if parts.value is not None else parts.elements
        return parts.element, echo.setting("xml", parts.element, value)

    def group(self, parts):
        """Echoes a ``<device_groups>``.

        Args:
            parts: The element.

        Returns:
            Its echo.
        """
        return echo.group("xml", parts.name, parts.polling_interval)

    def node(self, parts):
        """Echoes a node, keeping its maker and part for its type's method.

        Args:
            parts: The node.

        Returns:
            Its echo, and its maker and part.
        """
        return node_echo("xml", parts)

    def typed(self, parts):
        """Echoes a ``<type>`` and the nodes the reader hands it.

        Args:
            parts: The element.

        Returns:
            Its echo.
        """
        return echo.typed("xml", parts.name, parts.nodes)

    def command(self, parts):
        """Echoes a ``<commands>``.

        Args:
            parts: The element.

        Returns:
            Its echo.
        """
        return echo.command("xml", parts.from_, parts.sets)

    def placed(self, parts):
        """Echoes a ``<node>`` of the editor's ``<nodes>``.

        Args:
            parts: The element.

        Returns:
            Its echo.
        """
        return echo.placed("xml", parts.name, parts.x, parts.y)

    def aside(self, parts):
        """Echoes a ``<node>`` of the editor's ``<set-aside>``.

        Args:
            parts: The element.

        Returns:
            Its echo.
        """
        return echo.aside("xml", parts.name, parts.concern)

    def editor(self, parts):
        """Echoes ``<tcs-cfge>`` from its entries' echoes.

        Args:
            parts: The element.

        Returns:
            Its echo.
        """
        return echo.editor("xml", parts.nodes, parts.set_aside)

    def file(self, parts):
        """Echoes the whole file from its sections' echoes.

        Args:
            parts: The ``<configuration>`` element.

        Returns:
            Its echo.
        """
        return echo.file(
            "xml", description=parts.description, include_=parts.include,
            exports_=parts.exports, tcspecial=parts.tcspecial,
            device_groups=parts.device_groups, gateways=parts.gateways,
            vehicle=parts.vehicle, devices=parts.devices,
            commands=parts.commands, editor_=parts.editor,
            xml_schema_namespace=parts.xml_schema_namespace,
            xml_schema_location=parts.xml_schema_location)


def echo_text(language, text):
    """Reads a file through the handler for its language, which echoes
    each part as it is read.

    Args:
        language: ``"yaml"`` or ``"xml"``.
        text:     The file's text.

    Returns:
        The echo.

    Raises:
        tcsprotocol.handler.Refused: The file is refused, saying why and
            where.
    """
    if language == "yaml":
        return yaml.parse(text, YamlEcho())
    return xml.parse(text, XmlEcho())


if __name__ == "__main__":
    sys.exit(echo.main("echo-callbacks", echo_text))
