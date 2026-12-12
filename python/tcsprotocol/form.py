"""What a node sends the ground: a value in a unit, a decision, a whole
number, or bytes.

What each node sends is ``tcsprotocol::graph::fprime::Form``'s, with
``tcsprotocol::unit``'s table of units behind it, called through
``tcsprotocol._rust``: nothing here works it out. The type a node sends --
a structure's name, say, which the Yamcs mission database needs -- is read
from the configuration's own XTCE, which ``tcs-verify --xtce`` writes beside
it (see "The configuration's own XTCE" in ``docs/tcspecial-design.rst``).

* A value -- four bytes of a signed count of its unit's steps, most
  significant first (``compute::from_value``) -- is a number in its unit:
  a parameter of a value type, ``kelvin`` or ``metre_per_second``.
* A decision -- a ``boolean``, the one byte 1 or 0
  (``compute::from_decision``) -- is on or off.
* A whole number, ``u8`` to ``i64``, most significant byte first: a
  sensor's reading, or what a set of GPIO lines is.
* Every other node's data is bytes, as they came: a string, bytes, or a
  structure.

tcs-moc's plot window and the F´ bridge's dictionary know a node's data by
this, and so does the Yamcs mission database :mod:`tcsprotocol.yamcs`
generates; ``examples/thermostat-yamcs/tests/agrees.rs`` holds the answers
here to the Rust's for every node that reaches the ground.
"""

import xml.etree.ElementTree as ET
from dataclasses import dataclass
from pathlib import Path

from . import _rust

_form = _rust.form

#: The bytes a value takes on a link: ``compute::VALUE_BYTES``.
VALUE_BYTES = _form.VALUE_BYTES

#: A decision to assert and to unassert, as each travels:
#: ``compute::DECISION_ON`` and ``DECISION_OFF``: a ``boolean``, the one
#: byte 1 or 0.
DECISION_ON = _form.DECISION_ON
DECISION_OFF = _form.DECISION_OFF


@dataclass(frozen=True)
class Unit:
    """A unit a value may be in: one row of ``tcsprotocol::unit``'s
    table."""

    #: The Rust's name for it, ``Kelvin``, which names it where a symbol
    #: cannot: in an XTCE name, which allows no slash.
    variant: str
    #: How a file writes it: ``K``, ``m/s``.
    symbol: str
    #: What it is called in a sentence: ``kelvin``.
    name: str
    #: How many of the counts a value carries are in one of it.
    per_unit: float


#: Every unit, in the Rust's order: ``Unit::ALL``.
UNITS = tuple(Unit(variant, symbol, name, per_unit)
              for variant, symbol, name, per_unit, _ in _form.units())

#: Each unit's value type's name, by the unit's Rust name.
_TYPE_NAMES = {variant: type_name
               for variant, _, _, _, type_name in _form.units()}


def _unit(variant):
    """The unit of a Rust name.

    Args:
        variant: The name, ``Kelvin``.

    Returns:
        The :class:`Unit`.
    """
    return next(unit for unit in UNITS if unit.variant == variant)


def unit_of_symbol(said, what):
    """Reads the unit a file writes: ``Unit::of``.

    Args:
        said: The unit as the file wrote it: ``K``, ``V``, ``m/s``.
        what: What states it, for the complaint.

    Returns:
        The :class:`Unit`.

    Raises:
        ValueError: It is no unit there is, saying which there are.
    """
    try:
        return _unit(_form.unit_of(said))
    except ValueError as why:
        raise ValueError(f"{what}: {why}") from None


def unit_of_type_name(said, what):
    """Reads the value type a configuration names: ``Unit::of_type_name``.

    Args:
        said: The type's name: ``kelvin``, ``metre_per_second``.
        what: What states it, for the complaint.

    Returns:
        The :class:`Unit`.

    Raises:
        ValueError: It is no value type there is.
    """
    variant = _form.unit_of_type_name(said)
    if variant is None:
        every = ", ".join(_TYPE_NAMES.values())
        raise ValueError(f'{what}: "{said}" is not a value type. There are '
                         f"{every}")
    return _unit(variant)


def type_name(unit):
    """Names a unit's value type as a configuration does:
    ``Unit::type_name``.

    Args:
        unit: The :class:`Unit`.

    Returns:
        Its value type's name: ``kelvin``, ``metre_per_second``.
    """
    return _TYPE_NAMES[unit.variant]


@dataclass(frozen=True)
class Form:
    """What a node sends: ``Datum``, ``Value`` (with its :class:`Unit`),
    ``Decision``, ``Whole`` (with its type's name), ``Float`` (with its
    type's name), ``String`` or ``Structure``, as ``fprime::Form`` names
    them."""

    #: Which form: ``Datum``, ``Value``, ``Decision``, ``Whole``, ``Float``,
    #: ``String`` or ``Structure``.
    kind: str
    #: For ``Value``: its :class:`Unit`.
    unit: Unit = None
    #: For ``Whole``: the type's name, ``u8`` to ``i64``.
    whole: str = None
    #: For ``Float``: the type's name, ``f32`` or ``f64``.
    float: str = None
    #: For ``String`` and ``Structure``: what it holds, as the Rust writes
    #: it -- ``Some(16)``, ``None``, ``[("x", I16)]``.
    holds: str = None

    def __str__(self):
        """The form as the Rust's ``Debug`` writes it: ``Datum``,
        ``Value(Kelvin)``, ``Decision``, ``Whole(U8)``."""
        if self.kind == "Whole":
            return f"Whole({self.whole.upper()})"
        if self.kind == "Float":
            return f"Float({self.float.upper()})"
        if self.holds is not None:
            return f"{self.kind}({self.holds})"
        if self.unit is None:
            return self.kind
        return f"{self.kind}({self.unit.variant})"


DATUM = Form("Datum")
DECISION = Form("Decision")


def own_xtce(config):
    """Names a configuration's own XTCE: ``tcs_verify::own_xtce::path_of``.

    Args:
        config: The :class:`tcsprotocol.configuration.Configuration`.

    Returns:
        The file beside its top file, of its name with the extension
        ``.xtce``.
    """
    return Path(config.path).with_suffix(".xtce")


def type_of(config, source):
    """Finds the type a node sends the ground, as the configuration's own
    XTCE names it.

    Args:
        config: The :class:`tcsprotocol.configuration.Configuration`.
        source: The node's name.

    Returns:
        The type's name -- ``kelvin``, ``u8``, ``string``, ``bytes``, or a
        structure's -- or ``None`` for a node that does not reach the
        ground, which the document does not name.

    Raises:
        ValueError: The document is not there, does not read, or gives the
                    node a type it does not have.
        OSError: The document cannot be read.
    """
    path = own_xtce(config)
    try:
        root = ET.parse(path).getroot()
    except FileNotFoundError:
        raise ValueError(f"{path}: not there: tcs-verify --xtce "
                         f"{config.path} writes it") from None
    except ET.ParseError as why:
        raise ValueError(f"{path}: {why}") from None
    namespace = root.tag[1:].split("}", 1)[0] if "}" in root.tag else ""
    x = {"x": namespace}
    said = None
    for parameter in root.iterfind("./x:TelemetryMetaData/x:ParameterSet"
                                   "/x:Parameter", x):
        if parameter.get("name") == source:
            said = parameter.get("parameterTypeRef")
    if said is None:
        return None
    if not any(kind.get("name") == said for kind in root.iterfind(
            "./x:TelemetryMetaData/x:ParameterTypeSet/*", x)):
        raise ValueError(f'{path}: "{source}" is of the type "{said}", '
                         "which the document does not have")
    return said


def form_of(config, source):
    """Finds the form of what a node sends the ground: ``Form::of``.

    Args:
        config: The :class:`tcsprotocol.configuration.Configuration`.
        source: The node's name.

    Returns:
        A value's :class:`Form`, with its unit; :data:`DECISION` for a
        ``boolean``; a ``Whole`` form for a whole number -- a sensor's
        reading, what a set of GPIO lines is; a ``Float`` form for an
        ``f32`` or an ``f64``; a ``String`` form for a string; a
        ``Structure`` form for a structure; :data:`DATUM` for bytes, and for
        a node that does not reach the ground.

    Raises:
        ValueError: The configuration does not read.
    """
    kind, unit, whole = _form.form_of(str(config.path), source)
    if kind == "Value":
        return Form("Value", _unit(unit))
    if kind == "Whole":
        return Form("Whole", whole=whole)
    if kind == "Float":
        return Form("Float", float=whole)
    if kind in ("String", "Structure"):
        return Form(kind, holds=whole)
    return DECISION if kind == "Decision" else DATUM


def is_counted(said):
    """Whether a type is sent the ground after a count of its bytes:
    ``LinkType::is_counted``.

    Args:
        said: The type's name, as the configuration's own XTCE gives it.

    Returns:
        Whether it is: a ``string`` or ``bytes``, and not a structure.
    """
    return _form.is_counted(said)
