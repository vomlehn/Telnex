"""Reading a ``.xtcs`` file through methods shaped to XML.

The Python spelling of ``tcsprotocol::graph::handler::xml``, and a call
into it: the file is read by tcsprotocol's own reader, through libtcsmoc-c,
and each thing it holds is handed to a :class:`Handler`'s method as its
parts -- its element's attributes and text, what was made of each element
inside it, and where it starts -- inner things first. :class:`Tree` is the
handler that makes a :class:`~tcsprotocol.handler.tree.File`, the same one
the YAML spelling of the file makes.

A method that raises :class:`~tcsprotocol.handler.Refused` refuses the
file, which is then refused at the line and column of the element the
parts came from.
"""

import ctypes
from dataclasses import dataclass
from typing import Any, List, NamedTuple, Optional, Tuple

from . import _c
from . import tree as _tree

#: What an element of ``<tcspecial>`` holds: ``TEXT``, text, or
#: ``ELEMENTS``, elements with text (``TCS_XML_TEXT`` and
#: ``TCS_XML_ELEMENTS``).
TEXT, ELEMENTS = 0, 1


class Position(NamedTuple):
    """Where an element starts in the file."""

    #: The line, from one.
    line: int
    #: The column of its ``<``, in characters from one.
    column: int


@dataclass
class IncludeParts:
    """An ``<include name="zone" path="../zone"/>``."""

    #: The ``name`` attribute: the subdiagram's name.
    name: str
    #: The ``path`` attribute.
    path: str
    #: Where it starts.
    at: Position


@dataclass
class ExportsParts:
    """``<exports>``: the text of each element it holds, by terminal."""

    #: Each ``<world-in>``'s text.
    world_in: List[str]
    #: Each ``<world-out>``'s text.
    world_out: List[str]
    #: Each ``<moc-in>``'s text.
    moc_in: List[str]
    #: Each ``<moc-out>``'s text.
    moc_out: List[str]
    #: Where it starts.
    at: Position


@dataclass
class SettingParts:
    """An element of ``<tcspecial>``."""

    #: The element's name.
    element: str
    #: Its text, where it holds text; else None.
    value: Optional[str]
    #: Each element it holds and its text, where it holds elements; else
    #: None.
    elements: Optional[List[Tuple[str, str]]]
    #: Where it starts.
    at: Position


@dataclass
class GroupParts:
    """A ``<device_groups>``, which is one group."""

    #: The ``<name>``'s text.
    name: str
    #: The ``<polling_interval>``'s text, as written.
    polling_interval: str
    #: Where it starts.
    at: Position


@dataclass
class NodeParts:
    """A node: an element named for its section, and what it holds."""

    #: Its section: ``gateways``, ``vehicle`` or ``devices``.
    section: str
    #: Its type, from the ``<type>`` it is in.
    node_type: str
    #: The ``name`` attribute.
    name: str
    #: The ``<group>``'s text, or None.
    group: Optional[str]
    #: Every other element with text: its attributes, in the order written.
    attributes: List[Tuple[str, str]]
    #: Each attribute written as a list, with its values.
    listed: List[Tuple[str, List[str]]]
    #: Each ``<world-out>``'s text.
    world_out: List[str]
    #: Each ``<moc-out>``'s text.
    moc_out: List[str]
    #: Each ``<world-in>``'s text.
    world_in: List[str]
    #: Each ``<moc-in>``'s text.
    moc_in: List[str]
    #: Where it starts.
    at: Position
    #: The maker it is written under, ``ti`` or ``unknown``, for a
    #: device; None for any other type.
    manufacturer: Optional[str] = None
    #: The part number it is written under, ``ina226`` or ``unk-1``, for
    #: a device; None for any other type.
    part: Optional[str] = None
    #: The datasheet its part's entry gives, where it gives one.
    datasheet: Optional[str] = None


@dataclass
class TypedParts:
    """A ``<type name="i2c">`` of a node section, and its nodes."""

    #: The section.
    section: str
    #: The ``name`` attribute: the type.
    name: str
    #: What was made of each node, in the order written.
    nodes: List[Any]
    #: Where it starts.
    at: Position


@dataclass
class CommandParts:
    """A ``<commands>``, which is one binding."""

    #: The ``<from>``'s text.
    from_: str
    #: The ``<sets>``'s text: ``node.attribute``.
    sets: str
    #: Where it starts.
    at: Position


@dataclass
class PlacedParts:
    """A ``<node name="temp_1" x="34" y="34"/>`` of the editor's
    ``<nodes>``."""

    #: The ``name`` attribute.
    name: str
    #: The ``x`` attribute.
    x: int
    #: The ``y`` attribute.
    y: int
    #: Where it starts.
    at: Position


@dataclass
class AsideParts:
    """A ``<node name="s" concern="unread"/>`` of ``<set-aside>``."""

    #: The ``name`` attribute.
    name: str
    #: The ``concern`` attribute.
    concern: str
    #: Where it starts.
    at: Position


@dataclass
class EditorParts:
    """``<tcs-cfge>``."""

    #: What was made of each ``<node>`` of ``<nodes>``.
    nodes: List[Any]
    #: What was made of each ``<node>`` of ``<set-aside>``.
    set_aside: List[Any]
    #: Where it starts.
    at: Position


@dataclass
class FileParts:
    """The ``<configuration>`` element: its attributes and its sections."""

    #: The ``xmlns:xsi`` attribute, or None.
    xml_schema_namespace: Optional[str]
    #: The ``xsi:noNamespaceSchemaLocation`` attribute, or None.
    xml_schema_location: Optional[str]
    #: The ``<description>``'s text, or None.
    description: Optional[str]
    #: What was made of each ``<include>``.
    include: List[Any]
    #: What was made of ``<exports>``, or None.
    exports: Any
    #: What was made of each element of ``<tcspecial>``; None where the
    #: file has none.
    tcspecial: Optional[List[Any]]
    #: What was made of each ``<device_groups>``.
    device_groups: List[Any]
    #: What was made of each ``<type>`` of ``<gateways>``.
    gateways: List[Any]
    #: What was made of each ``<type>`` of ``<vehicle>``.
    vehicle: List[Any]
    #: What was made of each ``<type>`` of ``<devices>``.
    devices: List[Any]
    #: What was made of each ``<commands>``.
    commands: List[Any]
    #: What was made of ``<tcs-cfge>``, or None.
    editor: Any
    #: Where ``<configuration>`` starts.
    at: Position


class Handler:
    """A method for each thing an XML configuration holds, each given the
    thing's parts and returning what the handler makes of it. Each makes
    None unless overridden, so a handler overrides only those it needs."""

    def include(self, parts):
        """Makes something of an ``<include>``.

        Args:
            parts: An :class:`IncludeParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def exports(self, parts):
        """Makes something of ``<exports>``.

        Args:
            parts: An :class:`ExportsParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def setting(self, parts):
        """Makes something of an element of ``<tcspecial>``.

        Args:
            parts: A :class:`SettingParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def group(self, parts):
        """Makes something of a ``<device_groups>``.

        Args:
            parts: A :class:`GroupParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def node(self, parts):
        """Makes something of a node.

        Args:
            parts: A :class:`NodeParts`.

        Returns:
            What it makes, handed to :meth:`typed`.
        """
        del parts

    def typed(self, parts):
        """Makes something of a ``<type>``.

        Args:
            parts: A :class:`TypedParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def command(self, parts):
        """Makes something of a ``<commands>``.

        Args:
            parts: A :class:`CommandParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def placed(self, parts):
        """Makes something of a ``<node>`` of the editor's ``<nodes>``.

        Args:
            parts: A :class:`PlacedParts`.

        Returns:
            What it makes, handed to :meth:`editor`.
        """
        del parts

    def aside(self, parts):
        """Makes something of a ``<node>`` of ``<set-aside>``.

        Args:
            parts: An :class:`AsideParts`.

        Returns:
            What it makes, handed to :meth:`editor`.
        """
        del parts

    def editor(self, parts):
        """Makes something of ``<tcs-cfge>``.

        Args:
            parts: An :class:`EditorParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def file(self, parts):
        """Makes something of ``<configuration>``.

        Args:
            parts: A :class:`FileParts`.

        Returns:
            What it makes, which :func:`parse` returns.
        """
        del parts


class Tree(Handler):
    """The handler that makes a :class:`~tcsprotocol.handler.tree.File`."""

    def include(self, parts):
        """Makes an include.

        Args:
            parts: An :class:`IncludeParts`.

        Returns:
            The include.
        """
        return _tree.Include(parts.name, parts.path)

    def exports(self, parts):
        """Makes the exports.

        Args:
            parts: An :class:`ExportsParts`.

        Returns:
            The exports.
        """
        return _tree.Exports(parts.world_in, parts.world_out, parts.moc_in,
                             parts.moc_out)

    def setting(self, parts):
        """Makes an entry of ``<tcspecial>``.

        Args:
            parts: A :class:`SettingParts`.

        Returns:
            Its name and its text, or its elements as a dict.
        """
        if parts.elements is None:
            return parts.element, parts.value
        return parts.element, dict(parts.elements)

    def group(self, parts):
        """Makes a device group.

        Args:
            parts: A :class:`GroupParts`.

        Returns:
            The group.
        """
        return _tree.Group(parts.name, parts.polling_interval)

    def node(self, parts):
        """Makes a node.

        Args:
            parts: A :class:`NodeParts`.

        Returns:
            The node.
        """
        return _tree.Node(parts.section, parts.node_type, parts.name,
                          parts.group, dict(parts.attributes),
                          dict(parts.listed),
                          parts.world_out, parts.moc_out, parts.world_in,
                          parts.moc_in, manufacturer=parts.manufacturer,
                          part=parts.part, datasheet=parts.datasheet)

    def typed(self, parts):
        """Makes a type's nodes.

        Args:
            parts: A :class:`TypedParts`.

        Returns:
            The type.
        """
        return _tree.Typed(parts.section, parts.name, parts.nodes)

    def command(self, parts):
        """Makes a command binding.

        Args:
            parts: A :class:`CommandParts`.

        Returns:
            The binding.
        """
        return _tree.Command(parts.from_, parts.sets)

    def placed(self, parts):
        """Makes a node's place.

        Args:
            parts: A :class:`PlacedParts`.

        Returns:
            The place.
        """
        return _tree.Placed(parts.name, parts.x, parts.y)

    def aside(self, parts):
        """Makes a concern set aside.

        Args:
            parts: An :class:`AsideParts`.

        Returns:
            The concern.
        """
        return _tree.Aside(parts.name, parts.concern)

    def editor(self, parts):
        """Makes the editor's section.

        Args:
            parts: An :class:`EditorParts`.

        Returns:
            The section.
        """
        return _tree.Editor(parts.nodes, parts.set_aside)

    def file(self, parts):
        """Makes the file.

        Args:
            parts: A :class:`FileParts`.

        Returns:
            The file.
        """
        tcspecial = (None if parts.tcspecial is None
                     else dict(parts.tcspecial))
        return _tree.File(parts.description, parts.include, parts.exports,
                          tcspecial, parts.device_groups, parts.gateways,
                          parts.vehicle, parts.devices, parts.commands,
                          parts.editor, parts.xml_schema_namespace,
                          parts.xml_schema_location)


class Observing(Tree):
    """The handler that makes the tree, as :class:`Tree` does, and shows each
    thing to an observer as it is made: the observer's method of the same
    name, where it has one, is given what was made and where its element
    starts, and may raise :class:`~tcsprotocol.handler.Refused` to refuse
    the file."""

    def __init__(self, observer):
        """Makes the handler.

        Args:
            observer: What is shown each thing.
        """
        #: What is shown each thing.
        self.observer = observer


def _observed(name):
    """Makes the method of :class:`Observing` of a name.

    Args:
        name: The method's name.

    Returns:
        The method: :class:`Tree`'s, and then the observer's.
    """
    def method(self, parts):
        """Makes a thing as :class:`Tree` does, and shows it to the observer.

        Args:
            self:  The handler.
            parts: Its parts.

        Returns:
            What :class:`Tree` made.
        """
        made = getattr(Tree, name)(self, parts)
        seen = getattr(self.observer, name, None)
        if seen is not None:
            seen(made, parts.at)
        return made
    method.__name__ = name
    return method


# ---- The C structures ------------------------------------------------------


class _Position(ctypes.Structure):
    """``tcs_position``."""

    _fields_ = [("line", ctypes.c_size_t),  # the line
                ("column", ctypes.c_size_t)]  # the column


class _Include(ctypes.Structure):
    """``tcs_xml_include``."""

    _fields_ = [("name", ctypes.c_char_p),  # the name attribute
                ("path", ctypes.c_char_p),  # the path attribute
                ("at", _Position)]  # where it starts


class _Exports(ctypes.Structure):
    """``tcs_xml_exports``."""

    _fields_ = [("world_in", _c.Texts),  # each <world-in>'s text
                ("world_out", _c.Texts),  # each <world-out>'s text
                ("moc_in", _c.Texts),  # each <moc-in>'s text
                ("moc_out", _c.Texts),  # each <moc-out>'s text
                ("at", _Position)]  # where it starts


class _Setting(ctypes.Structure):
    """``tcs_xml_setting``."""

    _fields_ = [("element", ctypes.c_char_p),  # the element's name
                ("kind", ctypes.c_int),  # TEXT or ELEMENTS
                ("value", ctypes.c_char_p),  # the text, or NULL
                ("elements", _c.Pairs),  # the elements, or none
                ("at", _Position)]  # where it starts


class _Group(ctypes.Structure):
    """``tcs_xml_group``."""

    _fields_ = [("name", ctypes.c_char_p),  # the <name>'s text
                ("polling_interval", ctypes.c_char_p),  # its interval's text
                ("at", _Position)]  # where it starts


class _Node(ctypes.Structure):
    """``tcs_xml_node``."""

    _fields_ = [("section", ctypes.c_int),  # the section's number
                ("node_type", ctypes.c_char_p),  # its type
                ("manufacturer", ctypes.c_char_p),  # its maker, or NULL
                ("part", ctypes.c_char_p),  # its part number, or NULL
                # the datasheet its part's entry gives, or NULL
                ("datasheet", ctypes.c_char_p),
                ("name", ctypes.c_char_p),  # its name
                ("group", ctypes.c_char_p),  # its group, or NULL
                ("attributes", _c.Pairs),  # its attributes
                ("listed", _c.Listeds),  # its listed attributes
                ("world_out", _c.Texts),  # each <world-out>'s text
                ("moc_out", _c.Texts),  # each <moc-out>'s text
                ("world_in", _c.Texts),  # each <world-in>'s text
                ("moc_in", _c.Texts),  # each <moc-in>'s text
                ("at", _Position)]  # where it starts


class _Typed(ctypes.Structure):
    """``tcs_xml_typed``."""

    _fields_ = [("section", ctypes.c_int),  # the section's number
                ("name", ctypes.c_char_p),  # the type
                ("nodes", _c.Handles),  # its nodes' handles
                ("at", _Position)]  # where it starts


class _Command(ctypes.Structure):
    """``tcs_xml_command``."""

    _fields_ = [("from_", ctypes.c_char_p),  # the <from>'s text
                ("sets", ctypes.c_char_p),  # the <sets>'s text
                ("at", _Position)]  # where it starts


class _Placed(ctypes.Structure):
    """``tcs_xml_placed``."""

    _fields_ = [("name", ctypes.c_char_p),  # the name attribute
                ("x", ctypes.c_int32),  # the x attribute
                ("y", ctypes.c_int32),  # the y attribute
                ("at", _Position)]  # where it starts


class _Aside(ctypes.Structure):
    """``tcs_xml_aside``."""

    _fields_ = [("name", ctypes.c_char_p),  # the name attribute
                ("concern", ctypes.c_char_p),  # the concern attribute
                ("at", _Position)]  # where it starts


class _Editor(ctypes.Structure):
    """``tcs_xml_editor``."""

    _fields_ = [("nodes", _c.Handles),  # the places' handles
                ("set_aside", _c.Handles),  # the concerns' handles
                ("at", _Position)]  # where it starts


class _File(ctypes.Structure):
    """``tcs_xml_file``."""

    _fields_ = [("xml_schema_namespace", ctypes.c_char_p),  # or NULL
                ("xml_schema_location", ctypes.c_char_p),  # or NULL
                ("description", ctypes.c_char_p),  # or NULL
                ("include", _c.Handles),  # the includes' handles
                ("exports", ctypes.c_void_p),  # the exports' handle
                ("has_tcspecial", ctypes.c_int),  # whether it has one
                ("tcspecial", _c.Handles),  # its elements' handles
                ("device_groups", _c.Handles),  # the groups' handles
                ("gateways", _c.Handles),  # the gateways types' handles
                ("vehicle", _c.Handles),  # the vehicle types' handles
                ("devices", _c.Handles),  # the devices types' handles
                ("commands", _c.Handles),  # the commands' handles
                ("editor", ctypes.c_void_p),  # the editor's handle
                ("at", _Position)]  # where it starts


def _at(s):
    """Where an element starts.

    Args:
        s: The C structure, which has ``at``.

    Returns:
        A :class:`Position`.
    """
    return Position(s.at.line, s.at.column)


def _file(reading, s):
    """A file's parts.

    Args:
        reading: The reading.
        s:       The C structure.

    Returns:
        A :class:`FileParts`.
    """
    return FileParts(
        _c.text(s.xml_schema_namespace), _c.text(s.xml_schema_location),
        _c.text(s.description), reading.handles(s.include),
        reading.take(s.exports),
        reading.handles(s.tcspecial) if s.has_tcspecial else None,
        reading.handles(s.device_groups), reading.handles(s.gateways),
        reading.handles(s.vehicle), reading.handles(s.devices),
        reading.handles(s.commands), reading.take(s.editor), _at(s))


#: Each slot of the handler table: its name, its parts' structure, and what
#: makes the method's parts from them, in the header's order.
_SLOTS = (
    ("include", _Include,
     lambda r, s: IncludeParts(_c.text(s.name), _c.text(s.path), _at(s))),
    ("exports", _Exports,
     lambda r, s: ExportsParts(_c.texts(s.world_in), _c.texts(s.world_out),
                               _c.texts(s.moc_in), _c.texts(s.moc_out),
                               _at(s))),
    ("setting", _Setting,
     lambda r, s: SettingParts(
         _c.text(s.element), _c.text(s.value) if s.kind == TEXT else None,
         _c.pairs(s.elements) if s.kind == ELEMENTS else None, _at(s))),
    ("group", _Group,
     lambda r, s: GroupParts(_c.text(s.name),
                             _c.text(s.polling_interval), _at(s))),
    ("node", _Node,
     lambda r, s: NodeParts(
         _c.SECTIONS[s.section], _c.text(s.node_type), _c.text(s.name),
         _c.text(s.group), _c.pairs(s.attributes), _c.listeds(s.listed),
         _c.texts(s.world_out), _c.texts(s.moc_out), _c.texts(s.world_in),
         _c.texts(s.moc_in), _at(s), manufacturer=_c.text(s.manufacturer),
         part=_c.text(s.part), datasheet=_c.text(s.datasheet))),
    ("typed", _Typed,
     lambda r, s: TypedParts(_c.SECTIONS[s.section], _c.text(s.name),
                            r.handles(s.nodes), _at(s))),
    ("command", _Command,
     lambda r, s: CommandParts(_c.text(s.from_), _c.text(s.sets), _at(s))),
    ("placed", _Placed,
     lambda r, s: PlacedParts(_c.text(s.name), s.x, s.y, _at(s))),
    ("aside", _Aside,
     lambda r, s: AsideParts(_c.text(s.name), _c.text(s.concern), _at(s))),
    ("editor", _Editor,
     lambda r, s: EditorParts(r.handles(s.nodes), r.handles(s.set_aside),
                              _at(s))),
    ("file", _File, _file),
)

for _name, _, _ in _SLOTS:
    setattr(Observing, _name, _observed(_name))


class _Table(ctypes.Structure):
    """``tcs_xml_handler``."""

    _fields_ = ([(name, _c.callback(structure))
                 for name, structure, _ in _SLOTS]
                + [("drop", _c.DROP)])


def parse(text, handler):
    """Reads an XML configuration's text through a handler.

    Args:
        text:    The file's text.
        handler: A :class:`Handler`.

    Returns:
        What the handler's :meth:`Handler.file` made.

    Raises:
        OSError: libtcsmoc-c is not built or installed.
        Refused: The text is not XML, not in a configuration's shape, or the
                 handler refused it, with the line and column.
    """
    return _c.parse("tcs_xml_parse", _Table, _SLOTS, text, handler)
