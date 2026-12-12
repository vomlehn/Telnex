"""Reading a ``.ytcs`` file through methods shaped to YAML.

The Python spelling of ``tcsprotocol::graph::handler::yaml``, and a call
into it: the file is read by tcsprotocol's own reader, through libtcsmoc-c,
and each thing it holds is handed to a :class:`Handler`'s method as its
parts, inner things first -- a node's before its type's, every type's
before the file's. What a method returns is handed to the method of the
thing that holds it, in its parts; :class:`Tree` is the handler that makes
a :class:`~tcsprotocol.handler.tree.File`.

A method that raises :class:`~tcsprotocol.handler.Refused` refuses the
file, which is then refused with the path of keys and the line the reader
had got to.
"""

import ctypes
from dataclasses import dataclass
from typing import Any, List, Optional, Tuple

from . import _c
from . import tree as _tree

#: What the ``tcspecial`` entry holds: ``SCALAR``, a scalar, or
#: ``MAPPING``, a mapping of scalars (``TCS_YAML_SCALAR`` and
#: ``TCS_YAML_MAPPING``).
SCALAR, MAPPING = 0, 1


@dataclass
class IncludeParts:
    """An entry of ``include``: ``- { subdiagram: zone, path: ../zone }``."""

    #: The ``subdiagram`` scalar.
    subdiagram: str
    #: The ``path`` scalar.
    path: str


@dataclass
class ExportsParts:
    """The ``exports`` section: each terminal's sequence of names."""

    #: The ``world-in`` sequence.
    world_in: List[str]
    #: The ``world-out`` sequence.
    world_out: List[str]
    #: The ``moc-in`` sequence.
    moc_in: List[str]
    #: The ``moc-out`` sequence.
    moc_out: List[str]


@dataclass
class SettingParts:
    """An entry of the ``tcspecial`` section."""

    #: The key.
    key: str
    #: The scalar, for a scalar; else None.
    value: Optional[str]
    #: The mapping's keys and scalars, for a mapping; else None.
    mapping: Optional[List[Tuple[str, str]]]


@dataclass
class GroupParts:
    """An entry of ``device_groups``."""

    #: The ``name`` scalar.
    name: str
    #: The ``polling_interval`` scalar, as written.
    polling_interval: str


@dataclass
class NodeParts:
    """A node: a mapping under its type's entry."""

    #: Its section: ``gateways``, ``vehicle`` or ``devices``.
    section: str
    #: Its type, from its entry's key.
    node_type: str
    #: The scalar under its section's word.
    name: str
    #: The ``group`` scalar, or None.
    group: Optional[str]
    #: Every other scalar: its attributes, in the order written.
    attributes: List[Tuple[str, str]]
    #: Each attribute written as a list, with its values.
    listed: List[Tuple[str, List[str]]]
    #: The ``world-out`` sequence.
    world_out: List[str]
    #: The ``moc-out`` sequence.
    moc_out: List[str]
    #: The ``world-in`` sequence.
    world_in: List[str]
    #: The ``moc-in`` sequence.
    moc_in: List[str]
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
    """An entry of a node section: ``type i2c`` and its nodes."""

    #: The section.
    section: str
    #: The key, as written: ``type i2c``.
    key: str
    #: The type it names: ``i2c``.
    node_type: str
    #: What was made of each node, in the order written.
    nodes: List[Any]


@dataclass
class CommandParts:
    """An entry of ``commands``."""

    #: The gateway node the command arrives on.
    from_: str
    #: ``node.attribute``.
    sets: str


@dataclass
class PlacedParts:
    """An entry of the editor's ``nodes``."""

    #: The node.
    node: str
    #: Across.
    x: int
    #: Down.
    y: int


@dataclass
class AsideParts:
    """An entry of the editor's ``set-aside``."""

    #: The node.
    node: str
    #: The concern.
    concern: str


@dataclass
class EditorParts:
    """The ``tcs-cfge`` section."""

    #: What was made of each entry of ``nodes``.
    nodes: List[Any]
    #: What was made of each entry of ``set-aside``.
    set_aside: List[Any]


@dataclass
class FileParts:
    """The file: a mapping of sections."""

    #: The ``description`` scalar, or None.
    description: Optional[str]
    #: What was made of each entry of ``include``.
    include: List[Any]
    #: What was made of ``exports``, or None.
    exports: Any
    #: What was made of each entry of ``tcspecial``; None where the file
    #: has no such section.
    tcspecial: Optional[List[Any]]
    #: What was made of each device group.
    device_groups: List[Any]
    #: What was made of each entry of ``gateways``.
    gateways: List[Any]
    #: What was made of each entry of ``vehicle``.
    vehicle: List[Any]
    #: What was made of each entry of ``devices``.
    devices: List[Any]
    #: What was made of each command binding.
    commands: List[Any]
    #: What was made of ``tcs-cfge``, or None.
    editor: Any


class Handler:
    """A method for each thing a YAML configuration holds, each given the
    thing's parts and returning what the handler makes of it. Each makes
    None unless overridden, so a handler overrides only those it needs."""

    def include(self, parts):
        """Makes something of an include.

        Args:
            parts: An :class:`IncludeParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def exports(self, parts):
        """Makes something of the exports.

        Args:
            parts: An :class:`ExportsParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def setting(self, parts):
        """Makes something of an entry of ``tcspecial``.

        Args:
            parts: A :class:`SettingParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def group(self, parts):
        """Makes something of a device group.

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
        """Makes something of a type's entry.

        Args:
            parts: A :class:`TypedParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def command(self, parts):
        """Makes something of a command binding.

        Args:
            parts: A :class:`CommandParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def placed(self, parts):
        """Makes something of a node's place in the editor.

        Args:
            parts: A :class:`PlacedParts`.

        Returns:
            What it makes, handed to :meth:`editor`.
        """
        del parts

    def aside(self, parts):
        """Makes something of a concern the editor set aside.

        Args:
            parts: An :class:`AsideParts`.

        Returns:
            What it makes, handed to :meth:`editor`.
        """
        del parts

    def editor(self, parts):
        """Makes something of the editor's section.

        Args:
            parts: An :class:`EditorParts`.

        Returns:
            What it makes, handed to :meth:`file`.
        """
        del parts

    def file(self, parts):
        """Makes something of the file.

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
        return _tree.Include(parts.subdiagram, parts.path)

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
        """Makes an entry of ``tcspecial``.

        Args:
            parts: A :class:`SettingParts`.

        Returns:
            Its key and its value, or its mapping as a dict.
        """
        if parts.mapping is None:
            return parts.key, parts.value
        return parts.key, dict(parts.mapping)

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
        return _tree.Typed(parts.section, parts.node_type, parts.nodes)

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
        return _tree.Placed(parts.node, parts.x, parts.y)

    def aside(self, parts):
        """Makes a concern set aside.

        Args:
            parts: An :class:`AsideParts`.

        Returns:
            The concern.
        """
        return _tree.Aside(parts.node, parts.concern)

    def editor(self, parts):
        """Makes the editor's section.

        Args:
            parts: An :class:`EditorParts`.

        Returns:
            The section.
        """
        return _tree.Editor(parts.nodes, parts.set_aside)

    def file(self, parts):
        """Makes the file. YAML names no schema.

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
                          parts.editor)


class Observing(Tree):
    """The handler that makes the tree, as :class:`Tree` does, and shows each
    thing to an observer as it is made: the observer's method of the same
    name, where it has one, is given what was made, and may raise
    :class:`~tcsprotocol.handler.Refused` to refuse the file."""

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
            seen(made)
        return made
    method.__name__ = name
    return method


# ---- The C structures ------------------------------------------------------


class _Include(ctypes.Structure):
    """``tcs_yaml_include``."""

    _fields_ = [("subdiagram", ctypes.c_char_p),  # the subdiagram's name
                ("path", ctypes.c_char_p)]  # the file


class _Exports(ctypes.Structure):
    """``tcs_yaml_exports``."""

    _fields_ = [("world_in", _c.Texts),  # the world-in sequence
                ("world_out", _c.Texts),  # the world-out sequence
                ("moc_in", _c.Texts),  # the moc-in sequence
                ("moc_out", _c.Texts)]  # the moc-out sequence


class _Setting(ctypes.Structure):
    """``tcs_yaml_setting``."""

    _fields_ = [("key", ctypes.c_char_p),  # the key
                ("kind", ctypes.c_int),  # SCALAR or MAPPING
                ("value", ctypes.c_char_p),  # the scalar, or NULL
                ("mapping", _c.Pairs)]  # the mapping, or none


class _Group(ctypes.Structure):
    """``tcs_yaml_group``."""

    _fields_ = [("name", ctypes.c_char_p),  # the name
                ("polling_interval", ctypes.c_char_p)]  # the polling_interval


class _Node(ctypes.Structure):
    """``tcs_yaml_node``."""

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
                ("world_out", _c.Texts),  # its world-out sequence
                ("moc_out", _c.Texts),  # its moc-out sequence
                ("world_in", _c.Texts),  # its world-in sequence
                ("moc_in", _c.Texts)]  # its moc-in sequence


class _Typed(ctypes.Structure):
    """``tcs_yaml_typed``."""

    _fields_ = [("section", ctypes.c_int),  # the section's number
                ("key", ctypes.c_char_p),  # the key, as written
                ("node_type", ctypes.c_char_p),  # the type
                ("nodes", _c.Handles)]  # its nodes' handles


class _Command(ctypes.Structure):
    """``tcs_yaml_command``."""

    _fields_ = [("from_", ctypes.c_char_p),  # the gateway node
                ("sets", ctypes.c_char_p)]  # node.attribute


class _Placed(ctypes.Structure):
    """``tcs_yaml_placed``."""

    _fields_ = [("node", ctypes.c_char_p),  # the node
                ("x", ctypes.c_int32),  # across
                ("y", ctypes.c_int32)]  # down


class _Aside(ctypes.Structure):
    """``tcs_yaml_aside``."""

    _fields_ = [("node", ctypes.c_char_p),  # the node
                ("concern", ctypes.c_char_p)]  # the concern


class _Editor(ctypes.Structure):
    """``tcs_yaml_editor``."""

    _fields_ = [("nodes", _c.Handles),  # the places' handles
                ("set_aside", _c.Handles)]  # the concerns' handles


class _File(ctypes.Structure):
    """``tcs_yaml_file``."""

    _fields_ = [("description", ctypes.c_char_p),  # or NULL
                ("include", _c.Handles),  # the includes' handles
                ("exports", ctypes.c_void_p),  # the exports' handle
                ("has_tcspecial", ctypes.c_int),  # whether it has tcspecial
                ("tcspecial", _c.Handles),  # its entries' handles
                ("device_groups", _c.Handles),  # the groups' handles
                ("gateways", _c.Handles),  # the gateways types' handles
                ("vehicle", _c.Handles),  # the vehicle types' handles
                ("devices", _c.Handles),  # the devices types' handles
                ("commands", _c.Handles),  # the commands' handles
                ("editor", ctypes.c_void_p)]  # the editor's handle


def _file(reading, s):
    """A file's parts.

    Args:
        reading: The reading.
        s:       The C structure.

    Returns:
        A :class:`FileParts`.
    """
    return FileParts(
        _c.text(s.description), reading.handles(s.include),
        reading.take(s.exports),
        reading.handles(s.tcspecial) if s.has_tcspecial else None,
        reading.handles(s.device_groups), reading.handles(s.gateways),
        reading.handles(s.vehicle), reading.handles(s.devices),
        reading.handles(s.commands), reading.take(s.editor))


#: Each slot of the handler table: its name, its parts' structure, and what
#: makes the method's parts from them, in the header's order.
_SLOTS = (
    ("include", _Include,
     lambda r, s: IncludeParts(_c.text(s.subdiagram), _c.text(s.path))),
    ("exports", _Exports,
     lambda r, s: ExportsParts(_c.texts(s.world_in), _c.texts(s.world_out),
                               _c.texts(s.moc_in), _c.texts(s.moc_out))),
    ("setting", _Setting,
     lambda r, s: SettingParts(
         _c.text(s.key), _c.text(s.value) if s.kind == SCALAR else None,
         _c.pairs(s.mapping) if s.kind == MAPPING else None)),
    ("group", _Group,
     lambda r, s: GroupParts(_c.text(s.name), _c.text(s.polling_interval))),
    ("node", _Node,
     lambda r, s: NodeParts(
         _c.SECTIONS[s.section], _c.text(s.node_type), _c.text(s.name),
         _c.text(s.group), _c.pairs(s.attributes), _c.listeds(s.listed),
         _c.texts(s.world_out), _c.texts(s.moc_out), _c.texts(s.world_in),
         _c.texts(s.moc_in), manufacturer=_c.text(s.manufacturer),
         part=_c.text(s.part), datasheet=_c.text(s.datasheet))),
    ("typed", _Typed,
     lambda r, s: TypedParts(_c.SECTIONS[s.section], _c.text(s.key),
                            _c.text(s.node_type), r.handles(s.nodes))),
    ("command", _Command,
     lambda r, s: CommandParts(_c.text(s.from_), _c.text(s.sets))),
    ("placed", _Placed,
     lambda r, s: PlacedParts(_c.text(s.node), s.x, s.y)),
    ("aside", _Aside,
     lambda r, s: AsideParts(_c.text(s.node), _c.text(s.concern))),
    ("editor", _Editor,
     lambda r, s: EditorParts(r.handles(s.nodes), r.handles(s.set_aside))),
    ("file", _File, _file),
)

for _name, _, _ in _SLOTS:
    setattr(Observing, _name, _observed(_name))


class _Table(ctypes.Structure):
    """``tcs_yaml_handler``."""

    _fields_ = ([(name, _c.callback(structure))
                 for name, structure, _ in _SLOTS]
                + [("drop", _c.DROP)])


def parse(text, handler):
    """Reads a YAML configuration's text through a handler.

    Args:
        text:    The file's text.
        handler: A :class:`Handler`.

    Returns:
        What the handler's :meth:`Handler.file` made.

    Raises:
        OSError: libtcsmoc-c is not built or installed.
        Refused: The text is not YAML, not in a configuration's shape, or
                 the handler refused it, with the path of keys and the line.
    """
    return _c.parse("tcs_yaml_parse", _Table, _SLOTS, text, handler)
