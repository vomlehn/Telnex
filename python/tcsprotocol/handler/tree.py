"""The tree a configuration file's handlers make, the same from either
language: what the file says, section by section, each thing as it is
written and nothing worked out of it.

It is the Python spelling of what a file says rather than of the Rust's
``GraphFile``, which joins a listed attribute's values and makes a vote's
inputs of its ``world-in``: those are rules about what a configuration
means, and are stated once, in tcsprotocol.
"""

from dataclasses import dataclass, field
from typing import Dict, List, Optional, Union


@dataclass
class Include:
    """An include: a subdiagram and the file it is read from."""

    #: The subdiagram's name.
    subdiagram: str
    #: The file, from the including file's directory, without its extension.
    path: str


@dataclass
class Exports:
    """The names a file exports, by terminal."""

    #: The ``world-in`` names.
    world_in: List[str]
    #: The ``world-out`` names.
    world_out: List[str]
    #: The ``moc-in`` names.
    moc_in: List[str]
    #: The ``moc-out`` names.
    moc_out: List[str]


@dataclass
class Group:
    """A device group."""

    #: Its name.
    name: str
    #: Its interval, as written.
    polling_interval: str


@dataclass
class Node:
    """A node, as its file writes it."""

    #: Its section: ``gateways``, ``vehicle`` or ``devices``.
    section: str
    #: Its type.
    node_type: str
    #: Its name.
    name: str
    #: Its group, if it names one.
    group: Optional[str]
    #: Its attributes, each with its value as written. The order they are
    #: written in means nothing.
    attributes: Dict[str, str]
    #: Each attribute written as a list, with its values in order.
    listed: Dict[str, List[str]]
    #: Where its readings go: ``node.name`` each.
    world_out: List[str]
    #: Where what it sends back towards the vehicle goes.
    moc_out: List[str]
    #: The names a groundward line may arrive at it by.
    world_in: List[str]
    #: The names a line from the ground may arrive at it by.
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
class Typed:
    """One type's nodes, as a section groups them."""

    #: The section: ``gateways``, ``vehicle`` or ``devices``.
    section: str
    #: The type.
    node_type: str
    #: Its nodes, in the order written.
    nodes: List[Node]


@dataclass
class Command:
    """A command binding."""

    #: The gateway node the command arrives on.
    from_: str
    #: What it sets: ``node.attribute``.
    sets: str


@dataclass
class Placed:
    """Where the editor drew a node."""

    #: The node.
    node: str
    #: Across.
    x: int
    #: Down.
    y: int


@dataclass
class Aside:
    """A concern the editor set aside for a node."""

    #: The node.
    node: str
    #: The concern.
    concern: str


@dataclass
class Editor:
    """The editor's section."""

    #: Where each node was drawn.
    nodes: List[Placed]
    #: The concerns set aside.
    set_aside: List[Aside]


#: What an entry of the ``tcspecial`` section holds: a value, or names and
#: values under it.
Setting = Union[str, Dict[str, str]]


@dataclass
class File:
    """A configuration file, as it says itself."""

    #: Its description, if it has one.
    description: Optional[str] = None
    #: Its includes.
    include: List[Include] = field(default_factory=list)
    #: Its exports, if it has them.
    exports: Optional[Exports] = None
    #: Its ``tcspecial`` section, by key, if it has one.
    tcspecial: Optional[Dict[str, Setting]] = None
    #: Its device groups.
    device_groups: List[Group] = field(default_factory=list)
    #: Its ``gateways`` section's types.
    gateways: List[Typed] = field(default_factory=list)
    #: Its ``vehicle`` section's types.
    vehicle: List[Typed] = field(default_factory=list)
    #: Its ``devices`` section's types.
    devices: List[Typed] = field(default_factory=list)
    #: Its command bindings.
    commands: List[Command] = field(default_factory=list)
    #: The editor's section, if it has one.
    editor: Optional[Editor] = None
    #: The XML's ``xmlns:xsi`` attribute; None in YAML.
    xml_schema_namespace: Optional[str] = None
    #: The XML's ``xsi:noNamespaceSchemaLocation``; None in YAML.
    xml_schema_location: Optional[str] = None
