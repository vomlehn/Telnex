"""The beacon, as it goes on the link.

A beacon is text, and nothing but text: its fields in order, a colon between
each, so that a person reading a packet capture or a log reads it as it is,
with no decoder::

    tcspecial:1.2.3:e3b0c442...7852b855:42:normal:flight:locked:status-ok:89ab...4567:0123...cdef

which is the name, the version, the configuration's digest, the beacon's
number, ``restart`` or ``normal`` for the restart flag, ``flight`` or
``test`` for the flight check (whether the sender found test code in its run
or its build), ``locked`` or ``unlocked`` for the memory flag (whether the
sender's memory is locked into RAM), ``status-ok`` or ``ask-status`` for the
status flag (whether the ground should send QUERY_STATUS), the link digest
of what the sender worked out of its
configuration (``graph::link_table``) and the interface's digest, numbers
in decimal and digests in lower-case hex. A beacon carries no check of its
own: the transport under it checks it, as UDP's checksum does here.

What a beacon must say, and how it is read and packed, is
``tcsprotocol/src/beacon.rs``'s, called through ``tcsprotocol._rust``: a
datagram is read strictly, by the same code tcspecial's ground stations in
Rust read it with, and refused in the same words. This module is only the
shape Python is handed a beacon in.
"""

from dataclasses import dataclass

from . import _rust
from . import interface as _interface

_beacon = _rust.beacon

#: The name every beacon starts with.
BEACON_NAME = _beacon.BEACON_NAME
#: What the restart flag's field says when the flag is set -- the start has
#: not yet been matched, or has taken a RESTART -- and when it is clear.
RESTART_FLAG = _beacon.RESTART_FLAG
NORMAL_FLAG = _beacon.NORMAL_FLAG
#: What the flight check's field says of a run with no test code in it: one
#: under ``simulate: none``, from a build with no feature that never flies.
FLIGHT_CHECK = _beacon.FLIGHT_CHECK
#: What it says of a run that has test code in it or in its build, or whose
#: sender has not said: the value that claims less.
TEST_CHECK = _beacon.TEST_CHECK
#: What the memory flag's field says where the sender's memory is locked
#: into RAM, and where it is not.
LOCKED_FLAG = _beacon.LOCKED_FLAG
UNLOCKED_FLAG = _beacon.UNLOCKED_FLAG
#: What the status flag's field says where nothing QUERY_STATUS answers for
#: is wrong, and where something is and the ground should ask.
STATUS_OK_FLAG = _beacon.STATUS_OK_FLAG
ASK_STATUS_FLAG = _beacon.ASK_STATUS_FLAG
#: The longest a beacon is.
BEACON_BYTES = _beacon.BEACON_BYTES
#: Why a datagram is not a beacon: a :class:`ValueError`.
BeaconError = _beacon.BeaconError


@dataclass(frozen=True)
class Beacon:
    """What a beacon says."""

    #: Which beacon this is, counted by the tcspecial that sent it from one.
    sequence: int
    #: The version of the build that sent it: major, minor and patch.
    version: tuple
    #: The digest of the configuration file the sender read: thirty-two
    #: bytes, a SHA-256.
    digest: bytes
    #: The restart flag: set at every start of tcspecial and from a RESTART
    #: being taken, and clear once the start has taken a CONNECT whose
    #: configuration checksum is the one it runs.
    restart_flag: bool = False
    #: The interface the sender speaks: the digest of the XTCE documents it
    #: was built from, sixteen bytes. This tree's, where none is given.
    interface: bytes = None
    #: The digest of what the sender worked out of its configuration -- its
    #: ports, APIDs, message IDs and consolidations -- thirty-two bytes, a
    #: SHA-256: see ``tcsprotocol::graph::link_table``. Thirty-two zero bytes
    #: where none is given, which no configuration's is likely to be.
    links: bytes = None
    #: Whether the sender found no test code in its run or its build,
    #: checked before its first beacon: ``flight`` on the link where true,
    #: ``test`` where false. False where not given, which claims less. Said
    #: in every beacon, since any one beacon can be lost.
    flight: bool = False
    #: Whether the sender's memory is locked into RAM: ``locked`` on the
    #: link where true, ``unlocked`` where false. False where not given,
    #: which claims less.
    memory_locked: bool = False
    #: Whether the ground should send QUERY_STATUS, something the vehicle's
    #: status answers for being wrong: ``ask-status`` on the link where
    #: true, ``status-ok`` where false.
    ask_status: bool = False

    def __post_init__(self):
        if self.interface is None:
            object.__setattr__(self, "interface", _interface.of_this_tree())
        if self.links is None:
            object.__setattr__(self, "links", bytes(32))

    @staticmethod
    def read(datagram):
        """The beacon a datagram holds.

        A datagram that is longer than a beacon, is not text, or has a field
        out of its form is refused rather than read as far as it goes.

        Args:
            datagram: The bytes that arrived on the beacon link.

        Returns:
            The :class:`Beacon`.

        Raises:
            BeaconError: The datagram holds no beacon; the message says why.
        """
        (sequence, version, digest, restart_flag, interface, links,
         flight, memory_locked, ask_status) = _beacon.read(bytes(datagram))
        return Beacon(sequence=sequence, version=version, digest=digest,
                      restart_flag=restart_flag, interface=interface,
                      links=links, flight=flight,
                      memory_locked=memory_locked, ask_status=ask_status)

    def to_bytes(self):
        """This beacon as it goes on the link.

        Returns:
            The beacon packed as tcspecial packs it, at most
            ``BEACON_BYTES`` long.
        """
        return _beacon.to_bytes(self.sequence, tuple(self.version),
                                self.digest, self.restart_flag,
                                self.interface, self.links, self.flight,
                                self.memory_locked, self.ask_status)
