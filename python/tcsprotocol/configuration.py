"""What a ground station reads out of a tcspecial configuration.

A configuration is read by ``tcsprotocol::graph::Graph::load``, its includes
followed, and its ``tcspecial`` section settled by ``ci_config_of``, as
tcsmoc's client reads one: through ``tcsprotocol._rust``, so that a file is
refused here as it is everywhere, in the same words. Where the beacons are,
the command links, the software bus of a configuration that answers to cFS
and the APIDs of one that answers to Yamcs are what the Rust settled.
What is worked out of a configuration -- node ids, the port, APID or message
ID of every link, each consolidation's layout -- is read from the link table
libtcsmoc-c gives (:meth:`Configuration.links`), and the digest from
libtcsmoc-c too (:func:`digest`). Nothing here states a rule of its own.

A configuration without a ``tcspecial`` section is read, with its nodes,
and has no links to ask about: an included file, or one a test writes.
"""

import subprocess
from dataclasses import dataclass, field
from pathlib import Path

from . import _rust
from ._built import find_built
from . import sbn as _sbn

_configuration = _rust.configuration

#: Where the schemas are: a link to tcs-cfge's ``share/schema``, the one copy,
#: beside this module so that an installed package has them too, as the
#: XTCE documents are (see :mod:`tcsprotocol.interface`).
SCHEMAS = Path(__file__).resolve().parent / "schema"

@dataclass(frozen=True)
class Sbn:
    """The ``sbn`` section: the peer every link of the vehicle is carried
    over. ``tcsprotocol::Sbn``."""

    release: _sbn.Release
    #: ``SBN_IDENT``, the 48 bytes every subscription opens with.
    ident: bytes
    spacecraft_id: int
    #: The vehicle's processor ID.
    processor_id: int
    #: Where the vehicle binds, and where the far end is.
    local: "HostPort"
    peer: "HostPort"
    peer_processor_id: int
    max_message: int

    def ground_processor_id(self):
        """The processor ID a ground station joins the simulated far end
        as: see :func:`tcsprotocol.sbn.ground_processor_id`."""
        return _sbn.ground_processor_id(self.processor_id,
                                        self.peer_processor_id)


@dataclass(frozen=True)
class Bus:
    """A vehicle's links over a cFS software bus: its SBN peer, and the
    message IDs the ``tcspecial`` section states. ``tcsprotocol::Bus``."""

    sbn: Sbn
    first: int
    last: int
    cmd_msgid: int
    response_msgid: int
    cmd_base: int
    response_base: int
    tlm_base: int
    beacon_msgid: int


@dataclass(frozen=True)
class HostPort:
    """A host and a port, as ``address:port``."""

    address: str
    port: int

    def __str__(self):
        return f"{self.address}:{self.port}"

    @staticmethod
    def of(attribute, stated, any_port=False):
        """``stated`` as a host and a port: ``types::host_port_of``, or
        ``types::sender_of`` where ``any_port``.

        Args:
            attribute: The attribute it was stated as, for the error message.
            stated:    What the configuration says, as ``address:port``.
            any_port:  Whether port 0, any port from the host, is allowed: for
                       where the ground sends from, which the vehicle never
                       binds. ``tcsprotocol::types::sender_of``.

        Returns:
            The :class:`HostPort`, as written.

        Raises:
            ValueError: ``stated`` has no colon, no address, a space
                        around the address or the port, a port that is not
                        a number, or a port outside 1 to 65535 (0 to 65535
                        where ``any_port``).
        """
        return HostPort(*_configuration.host_port(attribute, stated,
                                                  any_port))


@dataclass(frozen=True)
class BeaconLink:
    """Where beacons come from and where they are received."""

    send: HostPort
    recv: HostPort


@dataclass(frozen=True)
class ApidUse:
    """One APID a configuration that answers to Yamcs uses, and what it
    carries: ``graph::telemetry::ApidUse``."""

    apid: int
    #: What it carries: ``beacon``, ``commands`` (both command links and
    #: their answers), ``uplink`` (what the ground sends a gateway_yamcs
    #: node), ``downlink`` (a source's data through one) or
    #: ``device_telemetry`` (a device nothing touches).
    carries: str
    #: What it is for, as a complaint names it.
    what: str
    #: The node whose data it carries -- the gateway node for an uplink, the
    #: source for a downlink or a device's telemetry -- or ``None``.
    node: str = None
    #: The gateway node a downlink goes through, or ``None``.
    gateway: str = None

    def may_share(self, other):
        """Whether two uses may be one APID: only a gateway node's commands
        and what reaches the ground through that same node, which their
        packet type tells apart. ``ApidUse::may_share``.

        Args:
            other: The other use.

        Returns:
            Whether the two may share an APID.
        """
        pair = {self.carries, other.carries}
        if pair != {"uplink", "downlink"}:
            return False
        uplink, downlink = ((self, other) if self.carries == "uplink"
                            else (other, self))
        return uplink.node == downlink.gateway


@dataclass(frozen=True)
class CommandLink:
    """The spacecraft command link: where the ground sends from, ``send``,
    and where the vehicle takes commands, ``recv``."""

    send: HostPort
    recv: HostPort


@dataclass
class Node:
    """One node, as the file writes it."""

    name: str
    node_type: str
    #: The section it is written in: ``gateways``, ``vehicle`` or
    #: ``devices``.
    section: str = ""
    #: Its attributes, by name: every child but its name, its type and its
    #: links.
    attributes: dict = field(default_factory=dict)
    #: The nodes each of its terminals is linked to, by terminal:
    #: ``{"world-out": ["gateway"]}``.
    links: dict = field(default_factory=dict)


@dataclass(frozen=True, order=True)
class Include:
    """One file another includes: ``graph::Include``.

    A subdiagram, by its own name, the file's path from the including file's
    directory without an extension, and the subdiagram whose file includes
    it. Any file may include others, the top file or an included one.
    """

    #: The subdiagram's name: no node's, and no other subdiagram's, in any
    #: file of the configuration.
    name: str
    #: The file's path, as the include gives it: ``graph::include_path``.
    path: str
    #: The subdiagram whose file wrote the include, or ``None`` where the top
    #: file did: not written in the file, but set as the include is read.
    within: str = None


@dataclass
class Configuration:
    """A configuration, as far as a ground station reads one."""

    path: Path
    #: The ``tcspecial`` section, flat: ``beacon.recv`` and the rest.
    tcspecial: dict
    #: Every node, by name: the order a file writes them in means nothing,
    #: and a node's node id is its place among the names.
    nodes: list
    #: The command bindings, each the gateway node a command arrives on
    #: and the ``node.attribute`` it sets: ``(from, sets)``.
    commands: list = field(default_factory=list)
    #: The other files the configuration is made of, as the files'
    #: ``include`` lists give them: each an :class:`Include`, its
    #: subdiagram's name, its path and the subdiagram that wrote it, a
    #: file's includes in its order, each followed by those of its own. See
    #: ``graph::include_path``.
    included: list = field(default_factory=list)
    #: The section as ``ci_config_of`` settled it: ``gateway``,
    #: ``beacon_interval`` in nanoseconds, and ``sockets`` or ``bus``, each
    #: keyed by the attribute it is stated as. ``None`` where there is no
    #: section.
    settled: dict = field(default=None, repr=False, compare=False)
    #: What :meth:`links` read, once it has.
    _links: dict = field(default=None, repr=False, compare=False)

    def node(self, name):
        """The node called ``name``.

        Args:
            name: The node's name.

        Returns:
            The :class:`Node`.

        Raises:
            ValueError: There is no node called ``name``.
        """
        for node in self.nodes:
            if node.name == name:
                return node
        raise ValueError(f'{self.path}: there is no node called "{name}"')

    def node_id(self, name):
        """A node's node id: its place among the configuration's nodes
        sorted by name, counting from nought, as ``graph::telemetry::ids``
        gives it in :meth:`links`.

        Args:
            name: The node's name.

        Returns:
            Its node id.

        Raises:
            ValueError: There is no node called ``name``, or as
                        :meth:`links`.
        """
        ids = self.links()["ids"]
        if name in ids:
            return ids[name]
        raise ValueError(f'{self.path}: there is no node called "{name}"')

    def setting(self, node, attribute, said):
        """What a SET_NODE carries to set one attribute of one node: the
        text given, encoded as the type the configuration's command binding
        gives the attribute, by ``graph::settings::encoded``.

        Args:
            node:      The node's name.
            attribute: The attribute, as its binding spells it.
            said:      The value, as text: ``"295.15"``.

        Returns:
            The value's bytes.

        Raises:
            ValueError: No binding names the attribute, or the text is not a
                        value of its type, saying which.
        """
        return _configuration.encoded_setting(str(self.path), node,
                                              attribute, said)

    def answers_over_bus(self):
        """Whether the vehicle answers over a software bus, as one that
        answers to cFS does: ``GatewayKind::on_bus``."""
        return self._section()["bus"] is not None

    def bus(self):
        """The software bus a vehicle that answers to cFS is on.

        Returns:
            The :class:`Bus`, or ``None`` for a configuration whose links are
            sockets.

        Raises:
            ValueError: There is no ``tcspecial`` section.
        """
        said = self._section()["bus"]
        if said is None:
            return None
        sbn = dict(said["sbn"])
        sbn["release"] = _sbn.release_of(sbn["release"])
        sbn["local"] = HostPort(*sbn["local"])
        sbn["peer"] = HostPort(*sbn["peer"])
        fields = {key: value for key, value in said.items() if key != "sbn"}
        return Bus(sbn=Sbn(**sbn), **fields)

    def node_command_msgid(self, name):
        """The message ID commands about a node are published under:
        ``device_command.cmd_base`` plus its node id, as :meth:`links`
        gives it.

        Args:
            name: The node's name.

        Returns:
            The message ID.

        Raises:
            ValueError: The configuration does not answer over a bus, there
                        is no such node, or as :meth:`links`.
        """
        return self._node_msgid(name, "node_commands")

    def node_answer_msgid(self, name):
        """The message ID the answers about a node are published under:
        ``device_command.response_base`` plus its node id, as
        :meth:`links` gives it.

        Args:
            name: The node's name.

        Returns:
            The message ID.

        Raises:
            ValueError: As :meth:`node_command_msgid`.
        """
        return self._node_msgid(name, "node_answers")

    def _node_msgid(self, name, carries):
        """The message ID that carries a node's commands or answers.

        Args:
            name:    The node's name.
            carries: ``node_commands`` or ``node_answers``.

        Returns:
            The message ID.

        Raises:
            ValueError: As :meth:`node_command_msgid`.
        """
        self._bus()
        self.node(name)
        for used in self.links()["msgids"]:
            if used["carries"] == carries and used["node"] == name:
                return used["msgid"]
        raise ValueError(f'{self.path}: "{name}" has no {carries} message ID')

    def downlink_msgid(self, gateway, source):
        """The message ID what ``source`` sends to the ``gateway_cfs`` node
        called ``gateway`` is published under: its ``tlm_base`` plus the
        source's node id, as :meth:`links` gives it.

        Args:
            gateway: The gateway node's name.
            source:  The name of the node whose data is received.

        Returns:
            The message ID.

        Raises:
            ValueError: Either node is missing, ``gateway`` is not a gateway
                        on a bus, ``source`` has no ``world-out`` link to
                        it, or as :meth:`links`.
        """
        node = self._gateway(gateway)
        if not _configuration.gateway_of(node.node_type)[1]:
            raise ValueError(
                f'{self.path}: "{gateway}" is a {node.node_type} node, whose '
                "data arrives at a socket: see downlink"
            )
        return self._link_to(gateway, source)["msgid"]

    def telemetry_msgids(self):
        """Every message ID the vehicle publishes on the bus, which a ground
        station subscribes to: the spacecraft's answers, the beacon, each
        node's answers, what each source drawn into a ``gateway_cfs`` node
        sends, and the telemetry of each device nothing touches -- the
        telemetry half of ``graph::telemetry::msgids``, as :meth:`links`
        gives it.

        Returns:
            The message IDs, sorted, each once.

        Raises:
            ValueError: The configuration does not answer over a bus, or as
                        :meth:`links`.
        """
        self._bus()
        return sorted({used["msgid"] for used in self.links()["msgids"]
                       if not used["command"]})

    def framed(self):
        """Whether every packet to and from the ground carries a CCSDS
        primary header, as one that answers to Yamcs does:
        ``GatewayKind::framed``."""
        sockets = self._section()["sockets"]
        return sockets is not None and "beacon.apid" in sockets

    def beacon_apid(self):
        """The APID the beacon carries as CCSDS telemetry: ``beacon.apid``.

        Returns:
            The APID.

        Raises:
            ValueError: The configuration does not answer to Yamcs.
        """
        self._framed()
        return self._section()["sockets"]["beacon.apid"]

    def command_apid(self):
        """The APID commands on both command links carry as telecommands,
        and their answers as telemetry: ``tcs_cmd.apid``.

        Returns:
            The APID.

        Raises:
            ValueError: As :meth:`beacon_apid`.
        """
        self._framed()
        return self._section()["sockets"]["tcs_cmd.apid"]

    def uplink_apid(self, gateway):
        """The APID what the ground sends the ``gateway_yamcs`` node called
        ``gateway`` carries as telecommands: its ``apid_base``.
        ``graph::reach::apid_base_of``.

        Args:
            gateway: The gateway node's name.

        Returns:
            The APID.

        Raises:
            ValueError: The configuration does not answer to Yamcs, there is
                        no such node, it is not a ``gateway_yamcs`` node, or
                        its ``apid_base`` is missing or not an APID.
        """
        self._framed()
        node = self._gateway(gateway)
        if node.node_type != "gateway_yamcs":
            raise ValueError(
                f'{self.path}: "{gateway}" is a {node.node_type} node, and '
                "only a gateway_yamcs node states an apid_base"
            )
        return _configuration.apid(f'"{gateway}" apid_base',
                                   node.attributes.get("apid_base") or "")

    def downlink_apid(self, gateway, source):
        """The APID what ``source`` sends to the ``gateway_yamcs`` node
        called ``gateway`` carries as telemetry: its ``apid_base`` plus
        the source's node id, as :meth:`links` gives it.

        Args:
            gateway: The gateway node's name.
            source:  The name of the node whose data is received.

        Returns:
            The APID.

        Raises:
            ValueError: As :meth:`uplink_apid`, ``source`` has no
                        ``world-out`` link to ``gateway``, or as
                        :meth:`links`.
        """
        self.uplink_apid(gateway)
        return self._link_to(gateway, source)["apid"]

    def untouched_devices(self):
        """The devices nothing in the drawing touches -- no link to or from
        them, no command binding naming them -- each of which reports over
        the section's ``device_telemetry``: ``graph::telemetry::of``, as
        :meth:`links` gives it.

        Returns:
            Their names, in order.

        Raises:
            ValueError: As :meth:`links`.
        """
        return [link["source"] for link in self.links()["links"]
                if link["gateway"] is None]

    def device_telemetry_link(self, device):
        """Where the telemetry of ``device``, which nothing touches, leaves
        the vehicle and arrives at the ground: ``device_telemetry``'s
        ``source_base`` and ``dest_base``, each counted on by its node id,
        as :meth:`links` gives them.

        Args:
            device: The device's name.

        Returns:
            The vehicle's :class:`HostPort` and the ground's.

        Raises:
            ValueError: The device is not one nothing touches, the
                        configuration answers over a bus, or as
                        :meth:`links`.
        """
        self._not_on_a_bus("a device's telemetry")
        link = self._untouched(device)
        return (HostPort.of("device_telemetry.source_base", link["vehicle"]),
                HostPort.of("device_telemetry.dest_base", link["ground"]))

    def device_telemetry_apid(self, device):
        """The APID the telemetry of ``device``, which nothing touches,
        carries as CCSDS telemetry: ``device_telemetry.apid_base`` plus its
        node id, as :meth:`links` gives it.

        Args:
            device: The device's name.

        Returns:
            The APID.

        Raises:
            ValueError: The configuration does not answer to Yamcs, the
                        device is not one nothing touches, or as
                        :meth:`links`.
        """
        self._framed()
        return self._untouched(device)["apid"]

    def apids(self):
        """Every APID the configuration uses, each checked: an APID, and
        used once. ``graph::telemetry::apids``, as :meth:`links` gives it.

        The beacon's and the command links', each ``gateway_yamcs`` node's
        ``apid_base``, every source drawn into one at that base plus its
        node id, and every device nothing touches at ``device_telemetry.apid_base``
        plus its node id. Two uses may share an APID only as
        :meth:`ApidUse.may_share` allows: tcs-verify refuses any other two.

        Returns:
            The :class:`ApidUse` of each, in that order: the gateway nodes,
            their sources, and the devices.

        Raises:
            ValueError: The configuration does not answer to Yamcs, or as
                        :meth:`links`, which names two uses of one APID.
        """
        self._framed()
        table = self.links()
        used = []
        for one in table["apids"]:
            carries = one["carries"]
            node = one["node"]
            gateway = one["gateway"]
            # The node of an uplink is its gateway; of a link, its source.
            what = carries if node is None else f'{carries} "{node}"'
            used.append(ApidUse(
                one["apid"], carries, what, node=node,
                gateway=gateway if carries == "downlink" else None))
        return used

    def _framed(self):
        """Refuses a question about APIDs of a configuration whose packets
        carry none.

        Raises:
            ValueError: The configuration does not answer to Yamcs.
        """
        if not self.framed():
            raise ValueError(
                f"{self.path}: this configuration's gateway is "
                f"{self._section()['gateway']!r}, not yamcs, so its "
                "packets carry no CCSDS header and it states no APIDs"
            )

    def _untouched(self, device):
        """The link of a device nothing touches.

        Args:
            device: The device's name.

        Returns:
            Its link, as :meth:`links` gives it.

        Raises:
            ValueError: There is no such node, or it is not a device
                        nothing touches.
        """
        for link in self.links()["links"]:
            if link["gateway"] is None and link["source"] == device:
                return link
        self.node(device)
        raise ValueError(
            f'{self.path}: "{device}" is not a device nothing in the '
            "drawing touches, so it does not report over "
            "device_telemetry: it goes where the drawing says"
        )

    def _section(self):
        """The ``tcspecial`` section, as the Rust settled it.

        Returns:
            The section: see :attr:`settled`.

        Raises:
            ValueError: The configuration has no ``tcspecial`` section.
        """
        if self.settled is None:
            raise ValueError(
                f"{self.path}: this configuration has no tcspecial section, "
                "so it states no links to the ground"
            )
        return self.settled

    def _address(self, attribute):
        """An address the section states, as the Rust settled it.

        Args:
            attribute: Its name, as ``beacon.recv``.

        Returns:
            The :class:`HostPort`.
        """
        return HostPort(*self._section()["sockets"][attribute])

    def _bus(self):
        """The bus, refusing a configuration that answers over sockets.

        Returns:
            The :class:`Bus`.

        Raises:
            ValueError: The configuration does not answer over a bus.
        """
        bus = self.bus()
        if bus is None:
            raise ValueError(
                f"{self.path}: this configuration answers over sockets, not a "
                "software bus: it states no message IDs"
            )
        return bus

    def _not_on_a_bus(self, what):
        """Refuses a question about sockets of a configuration on a bus.

        Args:
            what: What was asked for, as a clause.

        Raises:
            ValueError: The configuration answers over a bus, saying where
                        to look instead.
        """
        if self.answers_over_bus():
            raise ValueError(
                f"{self.path}: this configuration answers to cFS, so {what} "
                "is a message ID on its software bus and not a socket: read "
                "it from bus(), through tcsmoc.bus"
            )

    def beacon_link(self):
        """Where tcspecial's beacons go from and to.

        Returns:
            The :class:`BeaconLink` of ``beacon.send`` and ``beacon.recv``.

        Raises:
            ValueError: There is no ``tcspecial`` section, or the
                        configuration answers over a bus.
        """
        self._not_on_a_bus("its beacon")
        return BeaconLink(send=self._address("beacon.send"),
                          recv=self._address("beacon.recv"))

    def command_link(self):
        """The spacecraft command link: ``tcs_cmd.send`` and
        ``tcs_cmd.recv``.

        Returns:
            The :class:`CommandLink`.

        Raises:
            ValueError: As :meth:`beacon_link`.
        """
        self._not_on_a_bus("its command link")
        return CommandLink(send=self._address("tcs_cmd.send"),
                           recv=self._address("tcs_cmd.recv"))

    def node_command_link(self):
        """The node command link: ``device_command.source_base``, where the
        ground sends from, and ``device_command.dest_base``, where the
        vehicle takes the commands about nodes, and QUERY_THREADS.

        Returns:
            The :class:`CommandLink`.

        Raises:
            ValueError: As :meth:`beacon_link`.
        """
        self._not_on_a_bus("its node command link")
        return CommandLink(send=self._address("device_command.source_base"),
                           recv=self._address("device_command.dest_base"))

    def beacon_interval(self):
        """How often tcspecial beacons, in nanoseconds:
        ``beacon.default_interval``, as the Rust settled it. What the beacon
        indicator ages against -- see
        ``tcsmoc.beacon.Schedule.for_interval``."""
        return self._section()["beacon_interval"]

    def gateway_nodes(self):
        """The gateway nodes -- the links to what the vehicle answers to -- in
        the order of their names."""
        return [node for node in self.nodes
                if _configuration.gateway_of(node.node_type) is not None]

    def uplink(self, gateway):
        """Where the ground sends to the ``gateway`` node called ``gateway``.

        Args:
            gateway: The gateway node's name.

        Returns:
            The :class:`HostPort` it binds aboard, which is what leaves it by
            its ``moc-out`` links.

        Raises:
            ValueError: There is no such gateway node, or it states no
                        address, or its address is not ``address:port``.
        """
        node = self._gateway(gateway)
        address = node.attributes.get("address")
        if address is None:
            raise ValueError(
                f'{self.path}: "{gateway}" states no address, so it binds '
                "nothing aboard and the ground has nowhere to send to it"
            )
        return HostPort.of(f'"{gateway}" address', address)

    def downlink(self, gateway, source):
        """Where the ground receives what ``source`` sends to the gateway node
        called ``gateway``.

        Args:
            gateway: The gateway node's name.
            source:  The name of the node whose data is received.

        Returns:
            The :class:`HostPort`: the gateway's ``ground_base`` -- or
            ``bridge_base``, for an F´ gateway -- its port counted on by the
            source's node id, so that each source arrives on a port of its
            own, as :meth:`links` gives it.

        Raises:
            ValueError: Either node is missing, ``gateway`` is not a gateway
                        or is on a bus, ``source`` has no ``world-out`` link
                        to it, or as :meth:`links`.
        """
        node = self._gateway(gateway)
        attribute, on_bus = _configuration.gateway_of(node.node_type)
        if on_bus:
            raise ValueError(
                f'{self.path}: "{gateway}" is a {node.node_type} node, whose '
                "data is published on a software bus: see downlink_msgid"
            )
        link = self._link_to(gateway, source)
        return HostPort.of(f'"{gateway}" {attribute}', link["ground"])

    def is_consolidator(self, name):
        """Whether the node called ``name`` is a consolidator, as
        :meth:`links` lays out its consolidations.

        Args:
            name: The node's name.

        Returns:
            Whether it is one.

        Raises:
            ValueError: There is no such node, or as :meth:`links`.
        """
        self.node(name)
        return name in self.links()["consolidations"]

    def _link_to(self, gateway, source):
        """The link on which what ``source`` sends reaches ``gateway``.

        Args:
            gateway: The gateway node's name.
            source:  The source's name.

        Returns:
            The link, as :meth:`links` gives it.

        Raises:
            ValueError: ``source`` is missing, or has no ``world-out`` link
                        to ``gateway``, or as :meth:`links`.
        """
        self.node(source)
        for link in self.links()["links"]:
            if link["gateway"] == gateway and link["source"] == source:
                return link
        raise ValueError(
            f'{self.path}: "{source}" sends nothing to "{gateway}": it has '
            "no world-out link to it"
        )

    def links(self):
        """What the vehicle and the ground work out of this configuration:
        each node's node id, every link to the ground, every APID and
        message ID, each consolidation's layout and the link digest of all
        of it, as ``tcs-verify --links`` gives them. Read once, and kept.

        Read rather than worked out again here, so that the rules are
        stated once, in tcsprotocol: see ``graph::link_table``.

        Returns:
            The table, as a dictionary: ``link_digest``, ``ids``, ``links``,
            ``apids``, ``msgids`` and ``consolidations``.

        Raises:
            ValueError: tcs-verify is not built, or refuses the
                        configuration, saying why.
        """
        if self._links is None:
            self._links = link_table(self.path)
        return self._links

    def link_digest(self):
        """The link digest of the configuration, which tcspecial puts in
        every beacon: see :meth:`links`.

        Returns:
            The digest, as thirty-two hex digits.

        Raises:
            ValueError: As :meth:`links`.
        """
        return self.links()["link_digest"]

    def _gateway(self, name):
        """The gateway node called ``name``.

        Args:
            name: The node's name.

        Returns:
            The :class:`Node`.

        Raises:
            ValueError: There is no such node, or it is not a gateway node.
        """
        node = self.node(name)
        if _configuration.gateway_of(node.node_type) is None:
            raise ValueError(
                f'{self.path}: "{name}" is a {node.node_type} node, not a '
                "gateway node"
            )
        return node



def parse_interval(text):
    """A length of time as a configuration writes one, in nanoseconds:
    ``tcsprotocol::graph::parse_interval``.

    Args:
        text: The length of time: a number, a space and a unit, as ``500 ms``
              or ``1.5 s``.

    Returns:
        The length of time in nanoseconds.

    Raises:
        ValueError: ``text`` is not a length of time, saying why.
    """
    return _configuration.parse_interval(text)


#: The two spellings, by the flag that asks for each and the extension it is
#: written with: ``format::ConfigFormat`` in ``tcsprotocol``.
SPELLINGS = {"yaml": ".ytcs", "xml": ".xtcs"}

def choose(named, stem, default, chosen=None):
    """The configuration to read:
    ``tcsprotocol::format::Spelling::configuration``.

    ``named`` where one was named, and then ``chosen`` -- ``"yaml"`` or
    ``"xml"``, from ``--yaml`` or ``--xml`` -- has to agree with its
    extension, a file named ``.xtcs`` read as asked for in YAML being a command
    line that cannot both be right. Otherwise ``stem``, the example's path
    without an extension, in the spelling chosen, or in ``default`` where
    neither flag was given. The two flags together are refused before this,
    by the parser that reads them.

    Args:
        named:   The configuration named on the command line, or ``None``.
        stem:    The example's own configuration's path, without an
                 extension.
        default: The spelling, ``"yaml"`` or ``"xml"``, to read where no flag
                 chose one.
        chosen:  The spelling a flag chose, or ``None``.

    Returns:
        The path of the configuration to read, as text.

    Raises:
        ValueError: ``named``'s extension says one spelling and ``chosen``
                    the other.
    """
    if named is not None:
        named = str(named)
        suffix = Path(named).suffix.lower()
        spelled = {".ytcs": "yaml", ".xtcs": "xml"}.get(suffix)
        if chosen is not None and spelled is not None and spelled != chosen:
            raise ValueError(
                f"{named} is {spelled.upper()} and --{chosen} asks for "
                f"{chosen.upper()}: name the other file, or leave the flag off"
            )
        return named
    return f"{stem}{SPELLINGS[chosen or default]}"


def load(path):
    """Read the configuration at ``path``, YAML or XML by its extension,
    with every file its ``include`` list names: ``Graph::load``, and its
    ``tcspecial`` section settled as tcsmoc's client settles it.

    Args:
        path: The configuration file, named ``.ytcs``, for YAML, or
              ``.xtcs``, for XML.

    Returns:
        The :class:`Configuration` it says.

    Raises:
        ValueError: A file is refused, or the section is one no program
                    would fly, saying why and where.
    """
    path = Path(path)
    said = _configuration.load(str(path))
    return Configuration(
        path=path,
        tcspecial=said["tcspecial"],
        nodes=[Node(name=name, node_type=node_type, section=section,
                    attributes=attributes, links=links)
               for name, node_type, section, attributes, links
               in said["nodes"]],
        commands=said["commands"],
        included=[Include(name, path, within)
                  for name, path, within in said["included"]],
        settled=said["settled"],
    )


def came_from(stated, sender):
    """Whether a datagram from ``sender`` came from the socket the
    configuration names as ``stated``: ``types::came_from``.

    Args:
        stated: The :class:`HostPort` the configuration names.
        sender: The ``(address, port)`` pair the datagram came from.

    Returns:
        ``True`` if it came from there.
    """
    return _configuration.came_from((stated.address, stated.port), sender)


def find_tcs_verify():
    """Where tcs-verify is: see :func:`find_built`."""
    return find_built("tcs-verify")


def ambient(path, tcs_verify=None):
    """The simulated world's ambient temperature, in kelvin, from the
    simulator file beside a configuration, as tcs-verify reads it: by the
    rule tcs-sim reads it by, which is not restated here.

    ``None`` is not a failure. A run whose world states none shows none.

    Args:
        path:       The configuration file.
        tcs_verify: The tcs-verify program to run, or ``None`` to find one
                    with :func:`find_tcs_verify`.

    Returns:
        A pair: the temperature and ``None``; or ``None`` and the reason it
        cannot be had.
    """
    program = tcs_verify or find_tcs_verify()
    if program is None:
        return None, "tcs-verify is not built or on the PATH"
    try:
        done = subprocess.run([program, "--ambient", str(path)],
                              capture_output=True, text=True, timeout=30)
    except OSError as why:
        return None, f"{program} cannot be run: {why}"
    try:
        return float(done.stdout.strip()), None
    except ValueError:
        return None, (done.stderr.strip()
                      or f"{program} gave no temperature")


def write_own_xtce(path, tcs_verify=None):
    """Writes a configuration's own XTCE beside it, as tcs-verify does:
    ``tcs-verify --xtce``. For a configuration made where none is committed,
    as a test makes one; a shipped configuration's is committed beside it.

    Args:
        path:       The configuration file.
        tcs_verify: The tcs-verify program to run, or ``None`` to find one
                    with :func:`find_tcs_verify`.

    Returns:
        A pair: ``True`` and ``None``; or ``False`` and the reason it was
        not written, an old one beside the configuration having been
        removed, so that what the configuration no longer says is not read.
    """
    Path(path).with_suffix(".xtce").unlink(missing_ok=True)
    program = tcs_verify or find_tcs_verify()
    if program is None:
        return False, "tcs-verify is not built or on the PATH"
    try:
        done = subprocess.run([program, "--xtce", str(path)],
                              capture_output=True, text=True, timeout=60)
    except OSError as why:
        return False, f"{program} cannot be run: {why}"
    if done.returncode != 0:
        return False, done.stderr.strip() or f"{program} wrote nothing"
    return True, None


def link_table(path):
    """What the vehicle and the ground work out of a configuration, as
    ``tcs-verify --links`` prints it (``graph::link_table``), read through
    libtcsmoc-c: see :mod:`tcsprotocol.library`.

    Args:
        path: The configuration file.

    Returns:
        The table, as a dictionary.

    Raises:
        ValueError: libtcsmoc-c is not built or installed, or refuses the
                    configuration, saying why.
    """
    import yaml

    from tcsprotocol import library

    try:
        text = library.links_text(path)
    except OSError as why:
        raise ValueError(f"{path}: {why}") from why
    return yaml.safe_load(text)


def digest(path):
    """The configuration's digest, as the vehicle flying it works it out,
    read through libtcsmoc-c: see :mod:`tcsprotocol.library`.

    ``None`` is not a failure. A station that cannot digest its own
    configuration compares nothing, as the Rust ground programs do, and says
    so rather than claiming every beacon agrees.

    Args:
        path: The configuration file.

    Returns:
        A pair: the digest, as thirty-two hex digits, and ``None``; or
        ``None`` and the reason it cannot be had.
    """
    from tcsprotocol import library

    try:
        return library.digest_of_file(path), None
    except (OSError, ValueError) as why:
        return None, str(why)
