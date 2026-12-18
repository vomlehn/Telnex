"""The fixed commands, as they go on the link, in Python.

CONNECT, RESTART_ARM and RESTART are taken at any time, whatever either end is
running, and their layouts never change: they are stated in
``tcsprotocol/xtce/fixed-sha256.xtce``, apart from every other command, and
packed and unpacked by the Rust generated from it, ``tcsprotocol::Command`` and
``Telemetry``, called through ``tcsprotocol._rust``: a datagram is taken as
an answer only if its length is exactly what its opcode's layout gives.

What a ground station in Python needs of them is CONNECT, which a station
that only listens sends too: a vehicle sends nothing down but its beacons and
answers until a CONNECT carrying its configuration's checksum. A test that
stands in for the vehicle reads the CONNECT and answers it with
:func:`read_connect` and :func:`connect_answer`.
"""

from dataclasses import dataclass

from . import _rust

_fixed = _rust.fixed

#: The status a successful answer carries.
SUCCESS = _fixed.SUCCESS

#: The status versions this build reads QUERY_STATUS's answer by, oldest
#: first: the numbers QUERY_STATUS_VERSION may answer with that a station
#: built from it understands. They are ``tcsprotocol::status_version``'s,
#: which ``make status-version`` writes.
STATUS_VERSIONS = tuple(_fixed.STATUS_VERSIONS)


@dataclass(frozen=True)
class Answer:
    """A fixed answer, as the vehicle sent it."""

    #: Which command it answers: ``connect``, ``restart_arm`` or
    #: ``restart``.
    kind: str
    #: The sequence number of the command it answers.
    sequence: int
    #: Its status, :data:`SUCCESS` where the command was taken.
    status: int
    #: CONNECT's answer only, ``None`` in the others: the checksum of the
    #: configuration the vehicle runs, thirty-two bytes; its version, as
    #: major, minor and patch; and the newest sequence number it has taken.
    running: bytes = None
    version: tuple = None
    newest_taken: int = None


def connect(sequence, checksum):
    """A CONNECT, as it goes on the link.

    Args:
        sequence: The command's sequence number, 0 to 2**32 - 1.
        checksum: The checksum of the configuration this station read: the
                  thirty-two bytes, as ``bytes.fromhex`` gives them from what
                  tcs-verify prints.

    Returns:
        The datagram.
    """
    return _fixed.connect(sequence, bytes(checksum))


def answer(datagram):
    """The fixed answer a datagram holds, or ``None`` for one that is not
    exactly one.

    Args:
        datagram: The datagram received.

    Returns:
        The :class:`Answer`, or ``None`` where the datagram is not one of
        the three, or is longer or shorter than its opcode's layout.
    """
    read = _fixed.answer(bytes(datagram))
    return None if read is None else Answer(*read)


def read_connect(datagram):
    """The CONNECT a datagram holds, for a test that stands in for the
    vehicle.

    Args:
        datagram: The datagram received.

    Returns:
        Its sequence number and the checksum it carries, or ``None`` where
        the datagram is not a CONNECT.
    """
    return _fixed.read_connect(bytes(datagram))


def connect_answer(sequence, running, version=(0, 1, 0), newest_taken=None):
    """CONNECT's answer, a success, as the vehicle sends it: for a test that
    stands in for the vehicle.

    Args:
        sequence:     The sequence number of the CONNECT it answers.
        running:      The checksum of the configuration the vehicle runs.
        version:      The vehicle's version: major, minor and patch.
        newest_taken: The newest sequence number it has taken, or ``None``
                      for ``sequence``.

    Returns:
        The datagram.
    """
    return _fixed.connect_answer(
        sequence, bytes(running), tuple(version),
        sequence if newest_taken is None else newest_taken)
