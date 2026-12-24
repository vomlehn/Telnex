==============
tcs-sim Design
==============

.. contents:: Contents
   :depth: 3
   :local:

How tcs-sim, the device simulator, works and why: the simulator
configuration it reads, and the program. How a simulated device is told
from a real one, and how tcspecial waits for tcs-sim, are in Testing, in
`the tcspecial design <tcspecial-design.html#testing>`__.

Simulator Configuration Files
=============================
The tcspecial configuration describes devices. Simulating one takes more than
that description holds, and the extra does not belong in it: how often a
device produces a packet, and how it divides a packet into segments, are
choices about a simulation. They are stated in a separate file, which only
tcs-sim acts on. A shipped pair is ``examples/minimal/minimal.ytcs`` and
``minimal-sim.yaml`` beside it; the parser is ``tcsprotocol::sim_config``.

Requirement
    The parser lives with the other three configuration languages rather than
    inside tcs-sim. Both GUIs read this file now -- one to simulate devices
    and one to show what a configuration set says about them -- and a
    configuration language read by two programs cannot live inside one of
    them.

The format is chosen from the extension exactly as every other configuration
file's is, so a simulator configuration may be written in YAML or XML.

File Structure
--------------
A simulator configuration file has a description of its own, a ``tcs-sim``
section, which is required, and two sections that are optional.

tcs-sim
    What the simulator itself is configured with. Today that is one address:

    .. code-block:: yaml

       tcs-sim:
         ready: "127.0.0.1:4800"

    ``ready`` is the UDP address of the readiness socket, where the simulator
    says whether it has made its simulated devices; see `Waiting for the
    Simulator <tcspecial-design.html#waiting-for-the-simulator>`__. It is required, and every shipped simulator file states one.

simulated device groups
    Named groups of settings, each named by ``group``. A group carries what
    several simulated devices have in common, and may say whether they are
    simulated, with ``simulate``.

simulated devices
    The simulated devices themselves, grouped by type as a configuration's
    nodes are. Each names the data handler it simulates, by ``device``,
    may name a group, and may state settings of its own. Each
    has ``simulate``, from itself or from its group but not both: see
    `Saying Which Devices Are Simulated <tcspecial-design.html#saying-which-devices-are-simulated>`__.

.. code-block:: yaml

   simulated_device_groups:
     - group: zone_temps
       packet_interval: 100 ms
       simulate: true

   simulated_devices:
     - type network:
         - device: temp_1
           group: zone_temps
           protocol: udp

In XML a group is ``<group name="zone_temps">`` in one
``<simulated_device_groups>``, and a device ``<device name="temp_1">`` in
a ``<type name="network">`` in one ``<simulated_devices>``.

Requirement
    A simulated device's type is said once, by the entry it is written
    under: ``- type network:`` in YAML, ``<type name="network">`` in XML. A
    device that says a type of its own is refused, and so is a group that
    says one, a group's devices each having the type they are written
    under. A type is written once in a file, with at least one device
    under it, and a word that is no type of device is refused, listing the
    types.

Requirement
    An entry is named by its word -- ``device`` for a simulated device,
    ``group`` for a group, the ``name`` attribute of its element in XML --
    and one named by ``name:`` is refused, saying how one is named.

Requirement
    Nothing in a simulator file is in an order that means anything: not the
    types, not the devices of one, not the groups, and not the settings of
    an entry. Each list is held in name order, whatever order the file
    wrote it in, and tcs-sim makes and shows its simulated devices in the
    configuration's order, which is by name.

Requirement
    A simulator file in the shape before this one, each device an entry of
    its own with ``name:`` and ``type:`` and each group named by ``name:``,
    is refused at the line of its first entry, shown that entry in the shape
    it has now and told that ``tools/convert-format.py`` rewrites the file,
    keeping its comments.

.. table:: A simulated device's settings

   +--------------------+--------+---------------------------------------------+
   | Attribute          | Type   | Meaning                                     |
   +====================+========+=============================================+
   | simulate           | bool   | Whether the device is simulated: ``true``   |
   |                    |        | for tcs-sim to simulate it, ``false``       |
   |                    |        | for the real device. Required, from the     |
   |                    |        | device or its group and not both            |
   +--------------------+--------+---------------------------------------------+
   | packet_interval    | length | How long between packets, as a length of    |
   |                    | of     | time -- ``1 s``, ``500 ms`` -- or           |
   |                    | time   | ``continuous`` for as fast as the device    |
   |                    |        | can be driven                               |
   +--------------------+--------+---------------------------------------------+
   | segment_interval   | length | How long between the segments of one        |
   |                    | of     | packet, ``continuous`` included. Defaults   |
   |                    | time   | to the packet interval                      |
   +--------------------+--------+---------------------------------------------+
   | polling_interval   | length | How often what the kernel says nothing of   |
   |                    | of     | is read: the lines of a ``gpio-sim`` chip   |
   |                    | time   | that the vehicle drives, 20 ms by default;  |
   |                    |        | and the registers of a device on            |
   |                    |        | ``i2c-stub``, the packet interval by        |
   |                    |        | default, or 10 ms for a device that sends   |
   |                    |        | nothing. Refused for any other device, and  |
   |                    |        | for a chip simulated as its part            |
   +--------------------+--------+---------------------------------------------+
   | segment_size       | number | Bytes in one segment. Defaults to the whole |
   |                    |        | packet, whose size the tcspecial            |
   |                    |        | configuration gives                         |
   +--------------------+--------+---------------------------------------------+

**What it simulates.** Neither of these is a setting of the simulation.
The tcspecial configuration decides both, and they are stated here again only so
that the two files can be checked against each other.

.. table:: What a simulated device simulates

   +---------------------+--------+--------------------------------------------+
   | Attribute           | Type   | Meaning                                    |
   +=====================+========+============================================+
   | type                | string | The type of device this simulates, in the  |
   |                     |        | tcspecial configuration's own word:        |
   |                     |        | ``network``, ``device-file``, ``serial``,  |
   |                     |        | ``i2c``, ``spi``, ``can``, ``iio``,        |
   |                     |        | ``rpmsg``, ``gpio_in``, ``gpio_out``,      |
   |                     |        | ``gpio_inout`` or ``hdlc``. Not a          |
   |                     |        | setting of the entry: the type it is       |
   |                     |        | written under                              |
   +---------------------+--------+--------------------------------------------+
   | protocol            | string | Which transport, for a network device.     |
   |                     |        | Refused for every other type               |
   +---------------------+--------+--------------------------------------------+

**The device's own end of the link**, which nothing else states:

.. table:: The device's own end of the link

   +---------------------+--------+--------------------------------------------+
   | Attribute           | Type   | Meaning                                    |
   +=====================+========+============================================+
   | own_address         | string | The socket the device answers from: for a  |
   |                     |        | UDP device host:port, the host alone for   |
   |                     |        | any port, 0.0.0.0:port for any interface;  |
   |                     |        | for a Unix datagram one, a path. Optional, |
   |                     |        | and only for those                         |
   +---------------------+--------+--------------------------------------------+

**Fault injection settings**, each defaulting to no fault at all:

.. table:: Fault injection settings

   +------------------------+--------+-----------------------------------------+
   | Attribute              | Type   | Meaning                                 |
   +========================+========+=========================================+
   | drop_percent           | number | Packets in a hundred that are never     |
   |                        |        | sent                                    |
   +------------------------+--------+-----------------------------------------+
   | corrupt_percent        | number | Packets in a hundred with one byte      |
   |                        |        | altered                                 |
   +------------------------+--------+-----------------------------------------+
   | truncate_percent       | number | Packets in a hundred sent short of      |
   |                        |        | their size                              |
   +------------------------+--------+-----------------------------------------+
   | jitter                 | length | How late a packet may be, as a length   |
   |                        | of     | of time, chosen afresh for each one     |
   |                        | time   |                                         |
   +------------------------+--------+-----------------------------------------+
   | silent_after           | number | Packets after which the device sends no |
   |                        |        | more, the link still open. 0 is never   |
   +------------------------+--------+-----------------------------------------+
   | close_after            | number | Packets after which the device hangs    |
   |                        |        | up. 0 is never                          |
   +------------------------+--------+-----------------------------------------+
   | ignore_trigger_percent | number | Requests in a hundred a triggered       |
   |                        |        | device leaves unanswered                |
   +------------------------+--------+-----------------------------------------+

Requirement
    A simulated device takes each setting it does not state from the group it
    names.

Requirement
    A simulated periodic device has a packet interval, from itself or from
    its group. One with none is an error rather than a device driven at a
    rate nobody chose.

Requirement
    A simulated triggered device has no packet interval, and stating one is
    an error. It sends when tcspecial asks and at no rate of its own, so an
    interval here would govern nothing -- and a file that gave one has not
    understood which type of device it is simulating. The segment settings
    still apply: how a device divides an answer is its own business whichever
    way it was prompted.

Requirement
    A simulated triggered device sends one packet for each request it is
    sent, and nothing otherwise. A device that answered on a clock as well
    would be two types at once, and no file could say which rate was which.

Requirement
    The simulator refuses a triggered device it cannot hear a request on.
    Tcspecial opens a device file and reads it, so there is nothing for the
    simulator to be written to; and an I2C master's own read is the trigger,
    which a second master on the bus cannot see. A device that answered
    nothing would look exactly like a handler whose polling had stopped
    working.

What a Simulated Device Simulates
----------------------------------
The two files are joined by handler name and by nothing else, and a name is
exactly what survives a configuration set copied from another one. Two sets that
differ only in how their device is reached -- one a datagram socket, one a
stream -- therefore have simulator files that each parse perfectly well
against the other's devices, and the run that follows looks like a
device that never sends. So each simulated device says what it simulates,
and the statement is compared rather than used.

Requirement
    A simulated device states the type of device it simulates, by the type
    it is written under, and a network device the transport as well.
    Neither is taken from this file: the tcspecial configuration decides both,
    and a device that stated neither could not be checked against anything.

Requirement
    The two files cannot disagree about a device's type or its transport. A
    disagreement is an error naming the device and what each file says of it,
    rather than one file overriding the other: both describe the one device,
    so a disagreement means one of them is not the file that was meant.

Requirement
    A transport is stated by a network device and refused for every other
    type. A line, a bus or a peripheral is not reached by a transport, so one
    stated for it would govern nothing.

Requirement
    The type and the transport are written in the same words the tcspecial
    configuration uses, and the error that refuses a word that is neither
    lists the words that would have worked. The spellings are one table read
    from both files, so the two cannot come to disagree about what a type is
    called.

Requirement
    Where the device is is not stated here. The simulator takes it from the
    tcspecial configuration, which decides it, so this file stating it again
    would be a second place to keep in step and nothing gained:
    ``device_interface`` written here -- or ``address`` and ``port``, which
    that file spelled it before -- is refused with the file it belongs in, and
    with the pair this file does have.

What this file may say about an address is the other end of the same link: the
socket the simulated device answers from.

Requirement
    A simulated device may be given the socket it binds for itself, as
    ``own_address``: the host and the port together, as every address
    is written, either of which may be left to the system -- the host alone
    for any port, ``0.0.0.0:<port>`` for any interface. A file that writes
    ``own_port`` beside it, as one did before the two were one, is
    refused and told to write them together. Nothing in the link needs it --
    a handler learns where its device is from the first packet it gets -- but
    something outside the simulation may: a rule on a firewall, or a capture
    being read afterwards. Stated by neither file otherwise, so there is
    nothing for this to disagree with.

Requirement
    Only a datagram device has an address of its own to bind. A stream
    device is the end that waits, so it binds the address the tcspecial
    configuration gives it, and a second address stated here would be two
    answers to where it is; a device file, a line, a bus or a peripheral has
    no address at all.

Requirement
    A Unix datagram device answers from a path, so its ``own_address``
    is a path.

Requirement
    Neither end may be the other. A device told to bind its handler's own
    socket is refused here rather than left to fail at the bind, which says
    nothing about which file was wrong: two sockets cannot be one, and the two
    ends of a link are two sockets.

Requirement
    A file that states neither gets what every simulator file asked for before
    this existed: any interface and a port the system chooses, or for a Unix
    datagram device a path beside the handler's.

Requirement
    A group may carry the transport, like every other setting a device does
    not state, and never the type, which is the one a device is written
    under. A group whose devices are not all reached the same way leaves the
    transport with the devices: the thermostat's sensors share a rate and a
    terminal, and two of the three are on a different kind of bus from the
    third.

The Physical Model
------------------
Every other simulated device makes its bytes up. A buffer filled from a
random number generator exercises a link and nothing at all of a control loop:
three sensors sending noise never agree, so the vote over them produces
nothing anybody can check, and a thermostat downstream of it cannot be watched
holding a band.

A physical model is what makes them agree. It is the vehicle's physical parts --
a zone, the heaters that warm it -- each simulated alone and joined to the
others, and the simulated devices are joined to it: the sensors report the
zone's temperature, each in its own encoding, and the heaters' simulated
devices switch the heaters -- so what the vehicle reads is a consequence of
what the vehicle drove, and the whole loop can be watched closing.

The models the examples ship are small, each only what its example needs, but
nothing in the layer limits a model to that. A component is simulated alone and
reaches the others only through its terminals, so a model grows by adding
components and connections, and a new kind of part by adding a component type.
In the end it can be the entire vehicle: its power, its heat, its mass and its
motion together, so that a fault in one part shows wherever it would aboard.
The requirements below hold for a model of any size.

Requirement
    The model is in the simulator file, under ``world: physical:``, beside the
    simulated devices joined to it, so that one file says the whole of what the
    simulator simulates and a simulated device's ``connects`` names a terminal
    the same file says is there. The world also states ``ambient_temp``, the one
    temperature every thermal mass's surroundings are about, required where
    there is a zone. The world is YAML only: a simulator file written in XML has
    none, and one with a ``world`` or a ``physical`` element is refused.

Requirement
    The shapes a model had before are refused, each told where it goes: a
    simulator file naming a model in a file of its own,
    ``physics: zone-physics.yaml``; such a file given as a simulator file;
    a ``physics`` or ``physical`` section at the top of a simulator file;
    the world's model under ``physics``, its name until 2026-11-23, which
    is told to call it ``physical``; a zone stating its own
    ``environment``, which is the world's ``ambient_temp`` now; and a
    simulator file that still declares masses itself.

Requirement
    The model is the components it is made of, grouped by type as a
    configuration's nodes are, and a list of connections between them, as a
    configuration has links: ``components`` and ``connections``, under
    ``physical``. Each entry of ``components`` is ``type`` and a type, ``- type
    heater:``, holding the components of that type, each named by ``component``.
    The types are ``heater``, ``thermal_mass``, ``sun``, ``solar_array``,
    ``load``, ``bus``, ``battery``, ``engine``, ``body``, ``lander`` and
    ``joystick_3_4``, and a type of any
    other is refused; a ``thermal_zone``, which is what a ``thermal_mass`` was
    called before, is told the name it has now. A type is written once, with a
    component under it. Each type's settings, terminals and rules are stated
    once, in ``tcsprotocol::node::physical``; its arithmetic is the
    simulator's, in ``tcs_sim::physical``.

Requirement
    A ``thermal_mass`` has two heaters of its own, ``heater_1`` and
    ``heater_2``: inputs taking a decision, each adding its stated
    ``heater_1_power`` or ``heater_2_power`` to the mass's heat while it is
    on. A heater's switch -- a ``gpio_out`` or a ``gpio_inout`` -- may then be
    joined straight to the zone it warms, with no heater component between
    them, where nothing about the heater needs modelling but its power. A
    zone whose ``heater_N`` is joined and which states no power for it is
    refused, told what to write: a heater that switched and warmed nothing
    would be a model that looked right. Two, and fixed, because a
    component's terminals are its type's, and two heaters on one zone is what
    a vehicle that must not lose its only way to warm it carries.

Requirement
    Nothing in a model is in an order that means anything: not the types,
    the components of one, or the connections. The components are held in
    name order and the connections in the order of the names of the
    terminals they join, so that what tcs-sim does with a model is the same
    however it is written: an input that sums is given its outputs in that
    order, and of two events due at one moment, the one whose component's
    name sorts first happens first.

Requirement
    A model in the shape before this one, each component with a ``name`` and
    a ``type`` of its own, is refused at the line of its first component,
    shown it in the shape it has now and told that
    ``tools/convert-format.py`` rewrites the file.

Requirement
    Each type is one simple part, with its own words for what goes in and
    what comes out, rather than a whole assembly: a heater is switched
    ``on``, gives out ``heat``, draws ``current``, and says whether it is
    ``heating`` -- what a line sensing it reads, which is what it is doing
    rather than what it was told; a zone takes
    ``heat`` and has a ``temperature``. A vehicle is made by joining parts,
    so a part is written once and a different vehicle is different
    connections.

Requirement
    Each type's terminals are fixed, but for the controls and displays
    (`Controls and displays`_), whose terminals' type and, for a selector
    switch, number are stated by the file. A terminal is an input or an
    output, and carries a value in one unit, a decision, or one of the
    types a link in a configuration carries (`Typed links
    <tcspecial-design.html#typed-links>`__): a heater's ``heat`` is in
    watts and its ``on`` a decision, a zone's ``temperature`` in kelvin, a
    toggle switch's ``out`` the ``u16`` its file says. A connection goes
    from an output to an input of the same kind, written ``from:
    heater_1.heat`` and ``to: zone.heat``, and one joining two outputs, two
    inputs or two kinds is refused, naming both. A ``boolean`` is a type
    and not a decision: one is not joined to the other.

Requirement
    An input takes one output, or the sum of every output joined to it where
    its type says so: a zone's ``heat`` is the sum of its heaters'. A second
    output on an input that takes one, or a connection made twice, is
    refused. An input that must be joined -- a heater's ``on`` -- and is
    not, is refused: it is a part nothing can switch.

Requirement
    Every figure is written with its unit -- ``"283.15 K"``, ``"60 W"``,
    ``"20 J/K"`` -- and one without it, or in another unit, is refused,
    saying what to write. A bare ``60`` could be watts or kelvin a second,
    which differ by the zone's heat capacity. A fraction, which has no unit,
    is written bare.

Requirement
    A heater states its power at its nominal voltage and that voltage. A
    thermal mass sits in surroundings about the world's ``ambient_temp``,
    and states its time constant -- how long it takes to lose a given
    fraction of the difference between itself and its surroundings -- and
    its heat capacity, which turns a heater's watts into kelvin a second.

Requirement
    A simulated device is joined to one terminal by ``connects``, written
    as a connection's end is: ``connects: zone.temperature``. Joined to an
    output, it reports it; joined to an input, it drives it. A terminal the
    model does not have is refused, naming what it has.

Requirement
    A simulated sensor reporting a value sends it in the encoding of the
    conversion its readings go to. One reporting a decision sends the text ``1``
    or ``0``, again every packet interval and at once when it changes: it waits
    on the world for the change, and the world advances itself to each event it
    foresees at that event's moment on the wall clock, so the vehicle hears of a
    touchdown when it happens and not at the simulated sensor's next turn.

Requirement
    A simulated sensor joined to records -- a lander's ``sky``, its stars,
    made where its pane's are, in ``physical::sky``, so that a ground station
    drawing what it is sent shows the pane's sky -- sends a few whole records
    a packet, round and round, every packet interval: none is split between
    packets, so a packet lost costs only its own. While the input that
    quenches them holds their generation, it sends nothing.

Requirement
    A simulated actuator driving a decision takes ``1`` or ``0``, as a
    thermostat sends it. One driving a value takes four bytes of its unit's
    steps, as every value on a link is, and what reaches it must be values in
    that unit: a node sending another is refused, naming both units, since an
    engine reading newtons as a ratio would be at full throttle. The settings
    that joined a device to a thermal mass, ``reads``, ``heats``, ``output``,
    ``input`` and ``rate``, are refused, told what says it now.

Requirement
    An input is driven by one simulated actuator, and not by a simulated
    actuator and a connection. Two would each switch it over the other, and
    which was in force would depend on which the vehicle drove last.

Requirement
    A component nothing is joined to -- no connection and no simulated device
    -- is refused. It would be a state nothing reads and nothing changes, and
    the likeliest cause is a misspelled ``connects``.

Requirement
    ``tcs-verify`` reports every problem with a component at its line in
    the simulator file, a problem with the connections at the world's
    ``connections`` line, and one with the ambient temperature at its
    ``ambient_temp`` line.

**How the world advances**

The simulator makes one world of the model, which every simulated device joined
to it shares, and nothing ticks.

Requirement
    The world is brought up to a moment only when something needs it there: a
    simulated device reading an output, or driving an input. A world nobody
    asks about costs nothing.

Requirement
    Simulated time tracks the wall clock, a second for a second, because the
    vehicle at the other end of every link runs on the wall clock. It starts
    when the run begins -- the first time a running simulated device asks the
    world anything -- and not when the world is made: the simulated devices
    start stopped, and a world running on with nobody joined to it would have a
    lander on the ground before its radar was enabled. The mapping has a rate,
    so that a world can run faster than the wall clock where nothing at the
    other end needs it to keep pace; a run with tcspecial keeps it at one.

Requirement
    Between two moments every component is advanced with its inputs held, by
    its type's closed form where there is one, which is exact. The world is
    advanced whenever it is asked, so its intervals are whatever length the
    traffic makes them, and a method whose error grew with the interval
    would make the simulated values depend on how often somebody looked.

Requirement
    Where a component's behaviour changes inside an interval -- a battery
    reaching full, a body reaching the ground -- it foresees the moment, as
    its next event. The events wait in a queue, soonest first, one for each
    component, set again whenever the component's inputs change; the world
    advances to each in its order, lets it happen and goes on, so nothing is
    stepped across. The queue's room is the number of components, fixed
    when the world is made, and nothing is allocated once it runs.

Requirement
    What is at each input is worked out from every output as it stands at
    the start of an interval, and given again until it settles, so that a
    heater switched on is a zone warmed from that moment and not from the
    next one.

Requirement
    A component that foresees its next event at the moment it is already at,
    time after time, is stopped after ten thousand and the log says so: the
    world falls behind rather than every simulated device waiting on it for
    ever.

**A thermal mass and its heaters**

A heater's heat goes as the square of its supply voltage and its current as
the voltage, ``power * (1 + v)^2`` and ``power / voltage * (1 + v)`` with
``v`` the supply's departure from nominal, nought while it is off. A zone's
arithmetic is Newton's cooling with that heat held,

.. code-block:: text

   dT/dt = -(T - environment) / time_constant + heat / capacity

which over an interval has a closed form, and the zone is advanced by that
rather than integrated:

.. code-block:: text

   T(t + dt) = rest + (T - rest) * exp(-dt / time_constant)
   rest      = environment + heat / capacity * time_constant

``rest`` is where the zone would settle with that heat on for ever, and it is
the figure that says whether the heaters can win at all: with a fifty second
constant, twenty joules a kelvin and a hundred and twenty watts, it is three
hundred kelvin above the environment, which is the zone's surroundings: the
world's ``ambient_temp``, swinging and wandering as the zone says.

Requirement
    A zone starts at the world's ``ambient_temp``, and a heater off, unless the model
    states ``start``, and then there. Coming up cold is the case a
    thermostat exists for, and its first climb is worth watching; a model
    that would rather show the thermostat holding its band from the first
    reading states a start in the band, as the thermostat example's does.
    The start is one fixed figure and never drawn at random, so that every
    run of a model starts alike and two runs can be compared.

**A power bus**

A sun lights a solar array, the array supplies a bus, loads draw on it, and
what is left over charges a battery, or, in shadow, what the array cannot give
the battery makes up.

Requirement
    A sun gives out ``light``, a ratio: one in sunlight and nought in
    shadow. Its orbit's ``period`` and the fraction of it in shadow,
    ``eclipse``, are stated, and where round it it starts. The light changes
    all at once, so each change is an event, foreseen from the orbit.

Requirement
    A solar array takes ``light`` and gives out its full-sun ``current``
    times it, in amperes. The bus of a spacecraft without a regulator sits
    where its battery holds it, on the flat of the array's curve, where its
    current is very nearly its short-circuit figure.

Requirement
    A load gives out the ``current`` it draws, nought while its decision
    ``shed`` is asserted. A load nothing sheds is never shed.

Requirement
    A bus takes the sum of the sources joined to its ``supply`` and of the
    loads joined to its ``demand``, and gives out what is left over as its
    ``current``. It has no settings: a bus is its connections.

Requirement
    A battery takes what the bus has left over, ``offered``, and gives out
    its ``voltage``, the ``current`` that actually flows into it, and its
    ``charge``, the fraction of its ``capacity`` it holds. Its charge moves
    in a straight line with the current, and its voltage runs straight from
    ``empty`` to ``full`` with its charge, plus what its ``resistance``
    drops. A straight line reaches full or empty at a moment it can foresee,
    which is its next event, so it is never stepped past either.

Requirement
    A full battery takes no current: what would charge it is shunted, as a
    spacecraft's regulator does. An empty one is held at empty, and what is
    drawn is still drawn, its voltage below ``empty`` showing it: a cell past
    what it is rated for is outside what the model says.

**An engine and a body**

Requirement
    An engine takes its ``throttle``, a ratio held within nought and one,
    and gives out its ``force``, its full ``thrust`` times the throttle, and
    the ``flow`` of fuel that burns, the force over its specific impulse
    ``isp`` times standard gravity, in kilograms a second. Its ``fuel``
    falls in a straight line with the throttle held, and reaches nought at a
    moment it foresees, its next event; from then on it gives out nothing.

Requirement
    A body takes the sum of the forces joined to its ``force`` and of the
    flows joined to its ``flow``, and gives out its ``altitude``, its
    ``velocity``, up more than nought, and ``contact``, a decision asserted
    on the ground. It falls by the rocket equation with ``gravity``, whose
    closed form with the force and the flow held is

    .. code-block:: text

       v(t) = v - (F / q) ln(1 - q t / m) - g t
       x(t) = x + v t - g t^2 / 2 + (F m / q^2) h(q t / m)
       h(u) = (1 - u) ln(1 - u) + u

    with ``h`` taken by its series where ``u`` is small, where its two terms
    would cancel; with no flow it is the constant acceleration's.

Requirement
    Where a body reaches the ground has no closed form, and is found ahead
    of time, as its next event, by stepping that never passes it: the
    acceleration it has is the least it will have while the force and the
    flow are held, so the earliest it could reach the ground is where it
    would with that acceleration, and each step goes there. The steps close
    on the ground from above until within a micrometre. There it is set
    down, altitude and velocity nought and ``contact`` asserted, and stays
    until a force beating its weight lifts it.

**A lander and a joystick**

Requirement
    A lander takes ``throttle_x`` and ``throttle_y``, ratios held within
    minus one and one, positive pushing towards positive X, to the right,
    or positive Y, up. Each axis's force is its throttle times that axis's
    full thrust, and the fuel flows at the sum of the two forces' sizes
    over the specific impulse ``isp`` times standard gravity, so that its
    mass, ``dry_mass`` and the fuel left, falls as it flies. With the
    throttles held each axis is the body's rocket equation, sharing the
    mass, with ``gravity`` on Y alone; the tank running dry is a moment it
    foresees, and from then on there is no thrust. It gives out ``x`` and
    ``y``, the place between its feet; ``velocity_x`` and ``velocity_y``;
    ``fuel``, the fraction of a full tank left; ``landed`` and
    ``crashed``, decisions asserted while it is down; and
    ``acceleration_x`` and ``acceleration_y``, in metres a second a second,
    its thrust over its mass, with gravity on Y, and nought while it is
    down.

Requirement
    A lander's landscape is its display, ``width`` by ``height``; its
    ``ground``, points from the left edge to the right, each further right
    than the last, no steeper than 70 degrees between them, none below
    nought nor higher than 60% of the height; and its ``pad``, two of those
    points one after the other, level, at least as wide as the lander, its
    middle within the middle half of the width and no higher than a fifth
    of the height. It starts wholly within the display. A landscape
    breaking a rule is refused as it is read, saying which, since a lander
    flown over one is not the example it says it is.

Requirement
    A lander's ``appearance`` says how a window draws it, and nothing else:
    ``lander``, the default, drawn from its outline, with flame for its
    plumes and fragments for a crash's debris; or ``sleigh``, a picture of
    a sleigh with Santa Claus in it, fitted to the outline's extent, his
    sack emptying as the fuel burns, with sparkles for its plumes and
    wrapped presents for the debris, words of its own for a landing and
    a crash, and a reindeer flying across its sky now and then, one in
    each run of seven with a glowing red nose. Any other value is
    refused as it is read, naming the two it may be. The outline is what
    meets the ground under either, so that what is drawn is what lands.

Requirement
    A lander's ``chimney``, where it states one, is the height of a
    chimney as wide as the pad standing on it: the ground and the pad as
    stated are held to the landscape's rules, and the chimney is then
    built onto them, its walls each a millimetre's run of the ground
    rising from the pad's ends, its top the pad. Its top higher than 60%
    of the display's height is refused, as ground that high is. The
    window draws it as it stands, so that what is drawn is what a lander
    meets, but for the narrowing below its crown, which is narrower than
    any lander and so cannot be flown into.

Requirement
    The moment any of a lander's ``outline`` first meets the ground, or all
    of it leaves the display, is found ahead of time: there is no closed
    form for where a path meets a line of segments, so the path is looked
    at every 20 ms for half a second ahead, a step short enough that no
    landing a lander survives passes through a line of the ground between
    two looks, and the interval it is found in is halved until it is within
    0.1 ms. Where nothing is found, the end of the look is its next event,
    where it looks again. At that moment it has landed if all of it is over
    the pad, it meets nothing but the pad, and it is going no faster than
    ``landing_speed`` down and ``landing_drift`` sideways; landed, it is set
    down on the pad. Anything else is a crash. Crashed, it stays still for
    ``pause``, and landed, unless it lifts off, for ``pad_wait``, and then
    starts again where it started, at rest, with a full tank.

Requirement
    A ``joystick_3_4``, the three-armed joystick, takes ``set_x`` and
    ``set_y``, which nothing in the model
    drives: tcs-sim's window drives them as its joystick is moved, as a
    simulated actuator drives an input. It gives them out as ``x`` and
    ``y``, each held within minus one and one, for simulated sensors
    joined to them to report.

Requirement
    Each landing is rated in the lander's pane, at its top right, as
    *Efficiency N%*: the least propellant any pilot could have landed with,
    from the state the lander was taken in, over what was used; and as
    *Efficiency N% w/ Autoland* where Autoland flew it after the flight's
    first 2 s. It stays whole until the lander starts again or lifts off the
    pad, and then fades over 3 s of the window's clock, which stops while
    paused. A crash is not rated, nor anything flown after a lift-off from
    the pad, until the lander starts again.

The state a flight is rated from is the lander's place, speeds and mass as a
hand first took it -- from Autoland as the joystick was taken hold of -- or
as the flight began where no hand took it, a flight beginning as the lander
starts; so a landing from high and far away is not
marked down for where it began. A flight that starts by itself is
Autoland's until the joystick is taken, so Autoland's first 2 s are not
counted against it: taken at once, it was flown by hand. Autoland flying it
from one look at the lander to the next is counted to the second look, so a
hand taking it at 3 s took it from Autoland that had flown past 2 s
(``followed``). A lift-off after a landing is followed as ``Unrated``
until the next start, so that a landing is not followed by a second,
easier one from the pad. A restart chooses who flies before the flight is
followed, so that a flight Autoland starts is seen as Autoland's from its
first look, and the hand that takes it later is where it is rated from.
Propellant is counted as the change of velocity it buys: fuel flows as
``|Fx| + |Fy|``, so by the rocket equation the mass falls as ``exp(-D/ve)``,
``D`` being the integral of ``|ax| + |ay|``, and what was used is ``ve
ln(m0/m1)``. The least is a lower bound, worked out under physical more
generous than the lander's so that no rating can pass 100 %: thrust along X
is instant; thrust along Y is no more than full thrust over the mass the
visitor's lander had at touchdown, which the best flight, burning no more,
is never lighter than; and the terrain is ignored. What the landing must
still do is what the lander's must: end over the pad, end to end, within
``landing_speed`` down and ``landing_drift`` across. For a landing at a time
``T`` the two axes part: along X, a change at once to the speed that carries
it over the pad and another into the drift allowed; along Y, the change that
lands it at the pad's height, at no more than the landing speed, between
thrust spent all at the start and all at the end. The least over ``T``, up
to 600 s, is the bound (``landing_rating``). The autopilot, which is
cautious, rates about 48 % on the shipped landscape.

Requirement
    In a web page on a small screen, where the page shows none of the
    panels -- neither tcs-sim's beside the lander's pane nor another
    program's window -- and nobody flies the lander by hand, the pane says
    across its top how to reach them: *Drag up for the MOC's view, 1.3 s
    late* and *Drag left for the Moon's, live*. Never on Linux, whose
    windows show all of themselves.

What the page shows is told by the page, never asked for: tcsos's
``browser::page::watch_view`` works it out as anything on the page scrolls,
the page itself or the frame a window wider than the screen is scrolled
across in -- caught at the document, a scroll not rising from its frame --
as the page is resized, and as the window's canvas is, and says it through
tcs-ui's ``windows::watch_view``.

Controls and displays
~~~~~~~~~~~~~~~~~~~~~

Built: every requirement below is met. They are meant for examples and
for testing on a desk, not for operational use, and so each is as simple as
it can be while it still shows every value and takes every value needed.

A control is a part a person works by hand, in tcs-sim's window -- a toggle
switch, a selector switch, a slider -- and a display one that shows a
person what reaches it: an indicator light, a bar graph. A constant, which
nobody works, gives a fixed value to either. They are physical components,
as the joystick is, written in the simulator file's ``world`` section and
joined to simulated devices, so that the vehicle reads a control as it
reads any sensor and drives a display as it drives any actuator. A desk
with a panel of switches and lamps beside the vehicle is the case they are
for: the vehicle's software tested against a person's hand without the
panel built.

Each carries one of the types a link in a configuration carries:
``boolean``, ``u8``, ``u16``, ``u32``, ``u64``, ``i8``, ``i16``, ``i32``,
``i64``, ``f32`` or ``f64``, as ``types.xtce`` states them, ``f32`` and
``f64`` being added there for this (see `Typed links
<tcspecial-design.html#typed-links>`__).

.. table:: The controls and displays, and their terminals

   =================== ======== =================================================
   type                what     terminals
   =================== ======== =================================================
   ``bar_graph``       display  ``moc-in``, a number
   ``constant``        source   ``moc-out`` and ``world-out``, a number
   ``indicator_light`` display  ``moc-in``, a ``boolean``
   ``selector_switch`` control  ``moc-in``; one ``world-`` output per position,
                                named as the position is
   ``slider``          control  ``world-out``, a number
   ``toggle_switch``   control  ``moc-in``, ``world-out``
   =================== ======== =================================================

Requirement
    A control, a constant or a bar graph states its ``value_type``, one of
    the eleven above -- not ``type``, which the entry is already written
    under -- and every value it states -- an off value, a min, a max, a
    step, a start -- is written as a value of that type and refused where
    it is not one: ``300`` for a ``u8``, ``-1`` for a ``u16``, ``1.5`` for
    an ``i32`` or ``yes`` for a ``boolean`` (which is ``true`` or
    ``false``) is refused, naming the component, the setting, the type and
    the range the type allows. Its terminals carry that type, and a
    connection or a simulated device joining one to a terminal or a
    conversion of another type is refused, naming both.

Requirement
    What the vehicle or a constant sends a control or a display comes in on
    the moc side (``moc-in``), and what a simulated sensor reads of a
    control goes out on the world side (``world-out``, or a selector
    switch's positions), and a connection joins an output to an input on
    the same side. A ``moc-in`` must be joined.

Requirement
    A simulated sensor joined to a control's output sends the value in its
    type's encoding in ``types.xtce`` -- most significant byte first, a
    ``boolean`` one byte, ``1`` or ``0``, a float IEEE 754 -- again every
    packet interval and at once when it changes. A simulated actuator
    driving a display's input takes the same encoding, and a datum of
    another length is refused as it arrives and the display keeps what it
    showed, as an actuator's input does now.

Requirement
    A control's position, and so its output, is set only by a person in
    tcs-sim's window; nothing in the model or the vehicle moves it. A
    change reaches the world at once, as an event, so a simulated sensor
    joined to it sends it then and not at its next turn.

Requirement
    tcs-sim shows every control, constant and display in a pane of its
    own, *Controls and displays*, at the left of its device panels, in the
    order the file lists them, each under its name, but for a constant
    and an indicator light, which stand on their name's line, to its
    right. The pane is as wide as its widest line needs, and 160 pixels at
    least, so that nothing in it is cut off. It is shown only where the
    world has one. Not *Panel*, which is each simulated device's box.

Requirement
    Nothing in the pane says anything by colour alone, and every control in
    it is reached with Tab and worked from the keyboard, and tells a screen
    reader its role, its name and its value, as `Accessibility
    <accessibility.html>`__ describes. Its text is sized from tcs-sim's own
    type size, so that it grows with it.

**Toggle switch**

Requirement
    A ``toggle_switch`` takes ``moc-in`` and gives ``world-out``, both of
    its type, and is on or off. On, ``world-out`` is ``moc-in``; off, it is
    its ``off_value``, which is stated, there being no value right for
    every switch. It starts off, or as ``start`` says, ``on`` or ``off``.

Requirement
    It is drawn as a panel switch: a lever standing from a nut on a plate
    engraved *ON* above and *OFF* below, up for on and down for off. The
    lever's ball covers part of the engraving at the end it is thrown to
    and leaves the other's whole, so its position is read from the lever
    and the word left showing, never from a colour. A click throws it over,
    and so do Space and Enter once it has the keyboard.

**Selector switch**

Requirement
    A ``selector_switch`` takes ``moc-in``, of its type, and has from two
    to twelve ``positions``, written as a mapping from each position's
    name to its off value, in the order they run clockwise. Each position
    is a world-side output of that name, of its type: the chosen one gives
    ``moc-in``, and every other its own off value. It has no *Off*
    position: one is always chosen, and an off position is a position of
    its own. It starts at its first position, or at the one ``start``
    names. Twelve is the most a rotary selector switch commonly has, and
    gives the world a size it knows before it runs.

Requirement
    It is drawn as a knob with a pointer, its positions' names in a column
    to its right, top to bottom being clockwise, and a tick beside the knob
    aimed at each name, so that the pointer, the tick and the chosen name,
    set in bold, lie on one line. A click on a name turns it there; a click
    on the knob turns it one position clockwise, from the last round to
    the first; the mouse wheel over the knob turns it a position at a time,
    down for clockwise, and stops at either end; and the up and down arrow
    keys do as the wheel does once it has the keyboard.

**Constant**

Requirement
    A ``constant`` gives one fixed ``value``, of a number type, at both
    ``moc-out``, for a switch's input or a display, and ``world-out``, for
    a simulated sensor, for as long as the world runs, as a Simulink
    Constant block or a LabVIEW numeric constant does. A ``boolean``
    constant is refused: a toggle switch left alone is that.

Requirement
    It is drawn as its value engraved on a grey plate, with its type after
    it in small letters, so that it reads as fixed, not as a field to type
    in.

**Slider**

Requirement
    A ``slider`` gives ``world-out``, of a number type, from its ``min``
    to its ``max``, both stated and both inclusive, ``min`` less than
    ``max``. It moves by ``step`` where that is stated, and the range must
    then be a whole number of steps; otherwise a whole-number slider moves
    by one, or by as little more as keeps it to 4294967295 steps, and a
    float slider in hundredths of its range. It starts at ``start``, which
    must lie on a step where ``step`` is stated, or at ``min``. It lies
    ``horizontal``, ``min`` at the left, or ``vertical``, ``min`` at the
    bottom, as ``orientation`` says, ``horizontal`` where it does not. A
    ``boolean`` slider is refused: a toggle switch is that.

Requirement
    It is drawn as a knob on a track with its scale engraved beside it,
    and its value written beside its name, in its type's own form. It is
    dragged, or clicked where it should go; the mouse wheel over it moves
    it a step at a time, up for more; and the arrow keys do the same once
    it has the keyboard, right and up for more.

Requirement
    A scale's labels -- a slider's and a bar graph's -- are chosen by
    Wilkinson's extended algorithm (Talbot, Lin and Hanrahan, "An
    Extension of Wilkinson's Algorithm for Positioning Tick Labels on
    Axes", IEEE TVCG 2010), as many as the scale's length has room for,
    each on one line, none overlapping another, all within the pane, and
    only whole numbers for a whole-number type. Where none fit, its two
    ends are labelled, and where those do not fit either, none are.

**Indicator light**

Requirement
    An ``indicator_light`` takes ``moc-in``, a ``boolean``, and shows it
    lit or unlit: lit, its lens filled in ``on_colour`` with a glow round
    it and ``on_label`` beside it in bold; unlit, its lens white and
    ``off_label`` beside it. So whether it is lit is read from the fill and
    the words, never from a colour alone. It is unlit until a value reaches
    it.

Requirement
    ``on_colour`` is one of ``red``, ``orange``, ``yellow``, ``green``,
    ``blue``, ``sky_blue``, ``purple`` and ``grey`` -- the Okabe-Ito
    palette's, which a colour-blind reader can tell apart, with grey --
    ``green`` where it is not stated. ``white`` is refused: it is how the
    light looks unlit. ``red``, drawn in vermillion, is for
    safety-critical situations alone, as IEC 60073 keeps it. A label is
    one line of at most 16 characters, ``ON`` and ``OFF`` where they are
    not stated. ``show_labels: false`` leaves the words out, the lens,
    filled or white, still saying whether it is lit, and a screen reader is
    still told them; ``true`` is the default, and anything but ``true`` or
    ``false`` is refused.

**Bar graph**

Requirement
    A ``bar_graph`` takes ``moc-in``, of a number type, and states its
    ``min`` and ``max``, both inclusive, ``min`` less than ``max``. It
    fills ``(moc-in - min) / (max - min)`` of its length, worked out in
    ``f64``, in blue on grey. It lies ``horizontal``, filling from the
    left, or ``vertical``, filling from the bottom, as ``orientation``
    says, ``horizontal`` where it does not. A ``boolean`` bar graph is
    refused: an indicator light is that.

Requirement
    Its value is written beside its name, as its type writes it, whether
    or not it is in range; nothing else writes it.

Requirement
    A value outside ``[min, max]`` turns the whole bar yellow, striped
    black on the diagonal as ISO 3864 marks a hazard, but for a section at
    the end it passed, which holds a black arrow pointing on past ``max``
    or back past ``min``: a head spanning the bar on a short stem, wider
    across than it is long. The stripes stop short of that section. So out
    of range is read from the stripes and which way from the arrow, and
    nothing is drawn outside the bar. A value at ``min`` or ``max`` is in
    range. It is empty until a value reaches it.

**The vehicle in its surroundings**

**Experimental and provisional.** Everything under this heading is
experimental: it is not yet checked against a vehicle that flew, and its
figures are an engineer's first estimate, not a thermal analysis. It is
also provisional: it may change in ways a file written for it does not
survive, or become unsupported, depending on whether it proves useful.
Feedback is wanted -- what you modelled, what was hard to state, what it got
wrong and what you missed -- as an issue at
https://github.com/vomlehn/tcspecial/issues.

Built: every requirement below is met, as "What is built" below lists,
and what is left out is said so where it is left out.

Requirement
    A simulator file that uses any of what is under this heading is refused
    unless the program reading it is given ``--provisional-physical``; the
    refusal names what the file uses, the flag, and this section. Asking
    for the flag is how a user says they have read this, and know that
    relying on these parts is relying on something that may change or
    become unsupported. Given the flag, the program -- tcs-sim, tcs-verify,
    tcs-cfge, and tcs-moc, which passes it to the tcs-sim it starts -- reads
    the file as any other, and says once, in its log or its window, that it
    uses experimental and provisional parts of the model, naming them, and
    where to send feedback: the only way to learn whether they are worth
    keeping is to hear from the people who used them.

A model without these parts is a vehicle on its own: its zones lose heat
to one fixed temperature, its sun is on or off, and its devices work
whatever happens to its power and heat. A vehicle's worst days are the ones where those meet --
a battery run down in a long eclipse, a box cooling through a lunar night
until it stops answering -- and those are the days tcspecial's timeouts,
reconnection and shedding exist for. These requirements join the parts to
each other, to the Sun and the body the vehicle is at, and to the
simulated devices, while keeping what the model is: exact, the same
however often it is asked, and allocating nothing once it runs.
``thermal_link``, ``surface`` and ``structure`` have joined the types
above.

What is built: the flag and its refusal and notice
(``tcsprotocol::node::physical::provisional``); the body table; a sun's
distance and body, its orbit worked out from its altitude and beta angle,
and its day on a surface; a solar array's current by its light; a
thermal mass with no time constant; the named coatings; the
``thermal_link`` and the hand-written ``surface`` -- facing ``sun``,
``level``, ``nadir`` or ``space``, with the body's reflected sunlight and
its infrared; and the ``structure``, in each of its five attitudes, with
its solar cells' power taken from their heat. The masses links and
surfaces join are advanced together as one linear system
(``tcs_sim::node::physical::network``), with the battery's voltage
followed as a ramp; and ``at`` for heaters, loads, solar arrays and
batteries; and the devices the model can stop, by their supply and by
the temperature of the mass they are at
(``tcs_sim::node::physical::depends``); and a heater's and a load's heat
and current following their supply's voltage, a step at a time
(``tcs_sim::node::physical::supply``).

Most users want the first of these and none of the rest: a box in an
orbit, with things inside it, warmed by the Sun and its own electronics
and cooled by what it radiates. So a model says that much in a few words
-- a ``structure``, its size, its attitude and what each face is covered
with -- and every part says where in it it is. The pieces that do the work,
zones, surfaces and links, can still be written by hand by somebody who
needs a shape a box does not give.

*The spacecraft's structure*

Requirement
    A ``structure`` is the vehicle's outside and inside: a box of the
    ``size`` it states, three lengths along X, Y and Z (``"1 m, 1 m,
    1.5 m"``), made into seven thermal masses -- its six panels, named by
    the way each faces, ``+x``, ``-x``, ``+y``, ``-y``, ``+z`` and ``-z``,
    and its ``interior`` -- each panel with one surface facing out, and a
    link from each panel to the interior and to each panel it meets along
    an edge. Each is named as the structure and the place, ``bus.+x`` and
    ``bus.interior``, wherever a model names a mass.

Requirement
    A structure works out its masses' heat capacities and its links'
    conductances from its size, using an aluminium honeycomb panel's
    figures per square metre and an edge joint's per metre, which
    tcsprotocol states once; ``panel_capacity``, ``interior_capacity``
    and ``conductance`` override them. A user who knows only how big the
    vehicle is gets a model whose temperatures move at about the pace a
    real one's do, and one who has a thermal analysis can give its figures.

Requirement
    A part of the model, or a simulated device, says where in the vehicle
    it is with ``at``, naming a mass: ``at: bus.+x`` for a box bolted to the
    +X panel, ``at: bus.interior`` for one inside with nothing of its own
    to say. Its temperature is that mass's. What a heater, a load or a
    battery's losses give off as heat is added to that mass's, so that a
    vehicle's own electronics warm it, which is most of the heat inside a
    spacecraft; a solar array's power, which leaves as current, is not.
    ``at`` joins the part's ``heat`` to the mass's, as a connection
    written by hand would. A load's heat is all it draws, its current
    times the voltage at its ``supply``, which is joined to the battery's
    voltage: a load stating ``at`` with nothing joined to its supply is
    refused, since its heat would be nought. A battery's is what its
    resistance loses, the square of its current times its resistance.

Requirement
    A battery's voltage moves in a straight line between events, as its
    charge does, and what follows it -- a load's heat, an array's power --
    follows the line exactly: each output says how fast it is changing as
    well as where it is, the world sums the rates as it sums the values,
    and a mass the line reaches is advanced with a ramp in its drive as
    well as a constant and sinusoids. So the answer is the same however
    often the world is read, as everywhere else in the model.

*Attitude*

Requirement
    A structure states its ``attitude``, which way it points, as one of
    five words: ``sun_pointing``, +Z towards the Sun; ``nadir_pointing``,
    -Z towards the body it orbits and +X along its path; ``inertial``,
    fixed among the stars, its faces stated against the Sun's direction
    at the start; ``cruise``, between bodies, +Z square to the Sun and the
    vehicle turning about it once each ``spin_period``, twenty minutes
    unless stated, so that its four sides take the Sun in turn and none of
    them bakes or freezes, as Apollo's passive thermal control did on the
    way to the Moon; and ``landed``, on a body's surface, +Z up and +X
    north.
    From the attitude and the sun's orbit or day, tcs-sim works out how
    much of the sunlight, the body's reflected light and its infrared falls
    on each face, as each changes through the orbit or the day: the user
    names no angle.

Requirement
    The light on a face is the light on a face square to its source times
    the cosine of the angle between them, and nought while the source is
    behind it. Through an orbit or a day the cosine is a sine of the time,
    so it is advanced exactly, as the zone's swing is; the moments the
    source passes behind or comes round a face are foreseen, as events, as
    an eclipse is. The body's light and infrared on a face are what a face
    looking straight down takes, ``(R / (R + h))²`` of its sky, times the
    cosine of the face's tilt from straight down, and nought once the body
    is behind it. That is exact while the face sees the whole of the body's
    disc, and it gives nothing to a face edge on to the body, which in truth
    sees a sliver of it; the exact view factor of a flat plate to a sphere
    is not a sine of the time as an orbit turns a tilted face, so it could
    not be advanced exactly, and exactness is wanted more. A landed
    structure takes no heat from the ground beneath it: that is its
    masses' surroundings, if anything.

Requirement
    Left out, and said so here so that nobody relies on them: a structure
    turning from one attitude to another, a spin about any axis but
    ``cruise``'s, and a spin's wobble; one part shading another; heat
    radiated between parts inside the vehicle, for which the links to the
    interior stand; and heat pipes and loops. Each can be added if
    feedback asks for it; a turn between attitudes would be an input
    tcspecial drives.

*Coatings*

Requirement
    What a face is covered with is named, not given in figures: a face of
    a structure, under ``faces``, or a ``surface``, as its ``coating``, is
    ``white_paint``, ``black_paint``, ``radiator``, ``mli``, ``solar_cells``
    or ``bare_aluminium``, each a pair of an absorptivity and an
    emissivity tcsprotocol states once, from published values: white paint
    absorbing little of the Sun and giving off much heat, so it runs cool
    in sunlight; black paint absorbing nearly all of it; a radiator, an
    optical solar reflector, absorbing almost none and giving off much,
    which is what gets rid of heat; and a multi-layer blanket, which does
    neither and so keeps heat in. ``others`` names the coating of every
    face not named. ``absorptivity`` and ``emissivity`` override either
    figure, and a coating TCS does not know is refused, naming the ones it
    knows.

Requirement
    Solar cells turn part of the sunlight they absorb into power. A face
    covered in them may name the ``solar_array`` it is, and what that array
    gives out as current is then taken from the heat the face absorbs, so
    that a panel carrying its power away runs cooler than one that
    cannot. A ``solar_array`` says which mass it is on with ``at``, as a
    part does, and takes from it its current times the voltage at its
    ``supply``, which is joined to the battery's; the faces of solar cells
    on that mass then give up that and not their own share. A face of
    solar cells with no array on its mass loses their efficiency's share
    of what it absorbs, as though its power were always drawn. Either way
    an array is taken as giving out all it can, which a shunted array does
    not.

*Sunlight*

Requirement
    A sun may state where the vehicle is: its ``distance`` from the Sun, in
    astronomical units (``"1.52 AU"``), or the ``body`` it orbits or stands
    on, which gives that body's mean distance. Its ``light`` is then the
    sunlight on a face square to the Sun as a fraction of the Sun's at 1 AU,
    1361 W/m²: 1 at Earth, about 0.43 at Mars, and nought in shadow. A sun
    stating neither is at 1 AU, so every model written before gives the
    light it gave. The distance is fixed for a run: over the hours of a
    desk run the vehicle's distance from the Sun changes by nothing a
    reading would show.

Requirement
    A solar array's ``current`` is its current in full sunlight at 1 AU, as
    an array's datasheet gives it, and it gives out that times its light,
    so the same array gives less at Mars without being written again.

Requirement
    A sun in orbit round a ``body`` may state the orbit's ``altitude`` and
    its ``beta`` angle, between the orbit's plane and the direction of the
    Sun, in place of ``period`` and ``eclipse``, which are then worked out:
    the period from the body's mass and radius, and the fraction in shadow
    as ``acos(sqrt(h² + 2Rh) / ((R + h) cos β)) / π``, nought where β is
    past the angle beyond which the orbit never meets the shadow. Stating
    both is refused, naming the two: the figures could disagree. The
    light still changes all at once; the penumbra, seconds of a ninety
    minute orbit, is left out, as it is now.

Requirement
    A sun on a body's surface states the ``latitude`` it is at, which puts
    it there, and may state the Sun's ``declination``, nought unless stated, the
    season; its day is the body's solar day, the Moon's 29.5 Earth days or
    Mars' sol of 24 h 39 min, or ``day`` where it states one. It gives out
    ``light``, on a face square to the Sun, and ``overhead``, on a level
    face, the light times the sine of the Sun's elevation; both are nought
    while the Sun is down. Sunrise and sunset are its events, foreseen from
    the latitude and the declination, and a latitude where the Sun does not
    set or does not rise that day has none. Between them the elevation is a
    curve, and ``overhead`` is held as a staircase: a step each 360th of
    the day, a degree of the Sun's turn, at its value half way through the
    step. The steps fall at moments the day fixes, not when the world is
    asked, so a reading is the same however often it is taken. Only a sun
    on a surface may have ``overhead`` joined, and a file joining it to one
    in orbit is refused.

Requirement
    A sun stating a distance or a body and no orbit, neither ``period``
    nor ``altitude``, is between bodies: it is never in shadow, and its
    light never changes.

Requirement
    In orbit, a face also takes what the body sends: the sunlight it
    reflects, its albedo, at its strongest over the point beneath the Sun
    and nought in eclipse, and its own heat, the same all the way round.
    The surface works both out from its sun, which names the body, and
    from which way it faces; they are not terminals for a model to join.

Requirement
    The bodies are a table, stated once in tcsprotocol: Mercury, Venus,
    Earth, the Moon, Mars and Jupiter, each with its radius, its mass, its
    mean distance from the Sun, its solar day and its albedo. The heat a
    body gives off is not stated but worked out, as a body's in balance
    with the sunlight it absorbs, ``(1 - albedo) × flux / 4``, which gives
    Earth's 238 W/m² and Mars' 110. A body the table does not have is
    refused, naming the ones it has. A ``distance`` or a ``day`` stated in
    the model overrides the body's.

*Heat from and to space*

Requirement
    A ``surface`` is one face of the vehicle, on one thermal mass, which it
    names with ``at``. It states its ``area`` and its ``coating``, or its
    ``absorptivity``, the fraction of sunlight it absorbs, and its
    ``emissivity``, the fraction of a black body's heat it gives off and of
    the body's infrared it absorbs. A structure makes its own; a surface
    written by hand is for a shape a box does not give.
    It names the ``sun`` that lights it and which way it is ``facing``:
    ``sun``, square to the Sun; ``level``, up, on a body's surface;
    ``nadir``, down, at the body it orbits; or ``space``, away from
    everything, a radiator facing deep space, which only gives heat off and
    needs no sun. A face looking at the body takes its albedo and its heat
    times the fraction of its sky the body fills: its ``view_factor``, or,
    unstated, ``(R / (R + h))²``, which is that fraction for a face looking
    straight down.

Requirement
    A surface gives off heat as a black body does, its emissivity times
    σ T⁴ over its area, into space, whose own temperature is taken as
    nought. Fourth powers have no closed form once masses are joined, so a
    surface states the temperature it is meant to run near, ``reference``,
    and its loss is that line which touches the curve there,
    ``εσA(T_ref⁴ + 4 T_ref³ (T - T_ref))``. The model stays linear, so it
    is advanced exactly and the same however often it is asked. The cost is
    an error that grows away from the reference, and always the same way:
    a line touching T⁴ lies under it, so the loss is understated and the
    mass runs warm. With a reference of 300 K it is 4% short at 30 K above
    and 9% at 30 K below, and half at 60 K below, where little is given
    off at all. A surface whose mass runs more than 30 K from its reference
    says so, once, in the log, naming both, so that a model showing the
    wrong temperature is not believed.

Requirement
    A thermal mass may leave out its ``time_constant``. It then loses no heat
    to surroundings of its own, only through its surfaces and its links,
    which is how a vehicle in space is; and the world's ``ambient_temp``
    is required only where some mass has a time constant.

*Heat between zones*

Requirement
    A ``thermal_link`` joins two thermal masses, which it names with
    ``between``, and carries heat from the warmer to the cooler at its
    ``conductance`` times their difference, in W/K: a strap, a bolted
    joint, the legs of a lander standing on the ground. One mass named
    twice, or a mass the model does not have, is refused, naming it.

Requirement
    The masses joined by links, and their surfaces, are advanced together as
    one linear system, by its matrix exponential, which is its closed form,
    with what drives it -- heaters held, sunlight held, or following the
    sine of the orbit or the day -- solved with it, as a zone's swing is
    now. Each group's room is fixed when the world is made, as the event
    queue's is, so nothing is allocated once it runs. Advanced a mass at a
    time, with each link's heat held from the start of an interval, a
    model's temperatures would depend on how often somebody looked.

*Devices the model can stop*

Requirement
    A simulated device may state what it runs from, ``powered_by``, a
    voltage the model gives out (``battery.voltage``), and the least it
    runs on, ``min_voltage``. Below it the device goes silent, keeping its
    link open, as a silent device does under the faults below, because a
    part that has browned out answers nothing; a stream's connection is
    closed and listened for again, because the part at the other end has
    started again from nothing, and takes no connection until it is back.
    When the voltage is back above it, the device starts as it started the
    run: its counted faults count from there.

Requirement
    A simulated device placed with ``at`` may state the range it works in,
    ``min_temp`` and ``max_temp``. Outside it the device goes silent as an
    unpowered one does, and comes back when its mass's temperature is back
    in its range.

Requirement
    Power and temperature are looked at whenever the device looks at the
    world, every packet interval, and not foreseen as events. A device's
    silence shows only in the packets it does not send, which are sent only
    at those moments, so foreseeing the crossing would change nothing a
    reading shows.

Requirement
    A heater or a load may take its ``supply``, a voltage, in place of the
    steady one it states. A heater's heat then goes as the square of its
    supply over its nominal voltage, and its current as the supply, as its
    ``ripple`` already has them go; a load states whether it is
    ``resistive``, its current going as its supply, or ``regulated``, its
    power steady and its current going as the inverse; the law is its
    ``law``, ``steady``, as every load was before, unless stated, and a load
    stating one states the ``voltage`` it draws its ``current`` at. A
    supply is taken afresh every ``SUPPLY_STEP``, a second of simulated
    time, stated once in tcsprotocol, and held between, as a staircase: the
    current and the voltage each follow the other, so together they have
    no closed form, and held from one reading of the world to the next they
    would give a run that depended on how often it was read. The steps fall
    at moments the run fixes, foreseen as events, as a sun's ``overhead``
    does. At each, the battery and the loads following it are given their
    inputs again until they agree, to a part in a thousand million, and
    the log says so once if they do not, which a battery whose resistance
    is too much for its loads does not.

**What the bytes are**

A sensor has to send bytes the vehicle will read back as what it reports, and
the format, the scale and the offset are not the sensor's own: they are on the
conversion, ``to_kelvin`` or ``to_value``, its readings go to.

Requirement
    The encoding is taken from that node and not stated here. A scale written
    in both files is a scale that can disagree with itself, which would show
    up as a simulated temperature the vehicle reads back as a different one,
    with both files looking right.

Requirement
    A sensor whose readings reach no conversion is refused, and so is one
    whose readings reach two, and one whose conversion is in another unit
    than the terminal it reports. The first has no encoding to borrow, the
    second has no single answer, and the third would have a zone's
    temperature read back as volts.

Requirement
    A value the format cannot hold is clamped and not wrapped. A wrapped
    count is a sensor reporting the other end of its range, which is a fault
    the vehicle has no way to tell from a reading.

**What a heater's simulated device is**

Requirement
    A simulated actuator sends nothing. Being driven is the whole of
    what it is for, so a packet of its own would be bytes nothing reads.

Requirement
    It acts on what the vehicle decided as it arrives, whatever its packet
    interval, so how promptly a loop responds is the vehicle's affair alone:
    the vehicle cannot see a band crossed until its next sample, and the
    overshoot is the heaters' heat over that. A decision is not a reading --
    it says what the actuator should be now -- so none may wait for the
    device to look, behind others that are older. Lines on ``gpio-sim`` are
    looked at every ``polling_interval``, as "What a simulated device waits
    for" says.

Requirement
    It must be a kind of device the simulator can be driven through: a
    socket, or discrete lines on ``gpio-sim``, whose simulated device
    watches the lines the vehicle drives.

**What a simulated device waits for**

Requirement
    A simulated device's thread sleeps until there is something for it to do,
    and is woken by that thing: what the vehicle sent, or its connecting; the
    moment of the device's next packet; a change in what the device signals,
    foreseen or driven; its being enabled in its panel; and its being
    stopped. It does not wake to see whether one of them has happened. What
    it does is then as prompt as a real device's, and not a matter of how
    often it looks, and a device with nothing to do costs nothing.

Requirement
    Where nothing says that something has happened, the device looks, and
    these are the only places it does. The first two, which are devices that
    never announce anything, are read every ``polling_interval``; left out of
    the simulator file, that is 20 ms for lines, and for registers the packet
    interval, or 10 ms for a device that has none. The other two are looked
    at every packet interval, or every 10 ms by a device that has none.

    - The registers of a chip on ``i2c-stub``: the kernel says nothing of
      what is written to them.
    - The lines of a ``gpio-sim`` chip that the vehicle drives: the kernel
      says nothing of their changing.
    - Whether a device is back on, for a stream with no connection that
      depends on its power or its temperature, which are not foreseen.
    - A connection the system could not give, as with no descriptors left.

Requirement
    A pseudo-terminal whose far end was opened and then closed is waited on
    until it is opened again, through inotify: the kernel has the pty itself
    ready at once for as long as it is closed, so a wait on that would never
    sleep.

Requirement
    A quit signal -- SIGHUP, SIGINT or SIGTERM -- wakes a thread that sleeps
    until one comes, which has the window quit as its ``Quit All`` button
    does. The window does not look for one.

Requirement
    A stream whose far end goes away listens again, and takes the next
    connection, as a device that hangs up does. A vehicle started again then
    finds its devices, without their being started again too.

**Physically Realistic Noise**

A simulated sensor that reports the zone exactly agrees with the others to
the count, and a vote over sensors that always agree is never exercised.
Real readings go wrong in two places, and a loop treats them differently:
what goes wrong at a sensor is its own, and a vote can outvote it; what goes
wrong in the zone every sensor sees, and the heaters must work against it.

Requirement
    A sensor may state the noise on each reading, the accuracy its fixed
    calibration error is drawn within, a slow drift and its time, and its
    own lag, each as a datasheet gives it and in the unit of the terminal it
    reports, which is checked. The calibration error is drawn once a run,
    normally distributed with a third of the accuracy as its standard
    deviation and clamped to the accuracy, which is a bound most parts sit
    well inside.

Requirement
    A sensor may state how far the place it is on sits from what its
    terminal says, as its ``offset``: a body warmed in one place is not one
    temperature throughout.

Requirement
    A heater may state how its supply voltage varies, and how slowly.

Requirement
    A zone may state how its surroundings swing about the world's
    ``ambient_temp`` as a sine wave, and over what period, and how they
    wander at random, and how slowly.

Requirement
    Everything that wanders is an Ornstein-Uhlenbeck process stepped by its
    exact transition, so that its statistics do not depend on how often it
    is stepped, and starts where a settled one would be. The swing is in
    the zone's equation, whose closed form gains the swing's steady
    response, so it is advanced as exactly as the rest. A wander is held for
    an interval, which is exact for intervals much shorter than its time
    constant.

Requirement
    Each component and each sensor draws from a generator of its own, seeded
    from the run's seed and its name, so that a run with the same seed
    varies the same way whatever order the devices' threads ask in. The
    seed is the ``tcs-sim`` section's; without one tcs-sim chooses it, and
    says nothing of it at its start, so a run to be had again states one.

Requirement
    Every one of these is off unless stated, so a file that states none
    simulates the zone and its sensors exactly.

**A Simulated Thermostat**

The loop closes through tcspecial when the heaters are joined: the sensors
report the zone, the vehicle decides, the heaters warm it. To watch the zone and
the heaters with no tcspecial running, tcs-sim can simulate the vehicle's
thermostat too. It is ``tcs_sim::node::vehicle::thermostat``, the one vehicle
node the simulator has: everything else a vehicle computes runs on a workstation
as it runs aboard.

Requirement
    The simulator file's ``tcs-sim`` section may name a thermostat node of
    the configuration. tcs-sim then simulates it, taking its ``setpoint``
    and ``half_band`` from the configuration, which states them once.

Requirement
    Its sensors are the simulated devices reporting the world whose data
    reaches the node, and its heaters the simulated devices driving it that
    data from the node reaches. A node that is not a thermostat node, or
    that no such sensor reaches, or that reaches no such heater, is refused.

Requirement
    It reads what each sensor's simulated device sends, as it leaves: a dropped
    reading never arrives, and a truncated or corrupted one arrives as the
    vehicle would see it. The bytes are read as the conversion the sensor feeds
    reads them, ``Format::counts`` in tcsprotocol being the one reading both
    use, and a reading that conversion would refuse is ignored.

Requirement
    It decides on the median of each sensor's latest reading, as the example
    votes them, and asserts the decision to every heater on every reading,
    as the thermostat node does aboard.

Requirement
    It is never named with tcspecial running, whose own thermostat switches
    the same heaters.

Fault Injection
---------------
A device that always works exercises only the path where everything works.
The settings above have a simulated device misbehave in the ways a real one
does, so that a handler's own counting, framing, timeouts and reconnection can
be made to happen on purpose rather than waited for.

Requirement
    Fault injection settings appear in the simulator configuration file only.
    A tcspecial configuration file describes the devices a mission flies, and
    nothing flying is configured to drop a tenth of its packets; a fault
    stated there would also be read by tcspecial, which must be told what the
    device is meant to do rather than what the simulator is doing to it.

Requirement
    A fault setting is inherited from a group exactly as every other setting
    is. A group of flaky devices is as much a thing several devices share as
    a rate is.

Requirement
    A percentage is nought to a hundred. A larger number is an error naming
    the setting and the value, because it is a misunderstanding of the unit
    rather than a request for a severer fault.

Requirement
    A dropped packet is not counted as sent. The simulator's counters and the
    handler's are what tell a dropped packet from a lost one, and counters
    that agreed about a packet that never existed could not.

Requirement
    A corrupted byte is never the byte it was, and a truncated packet is
    always shorter than its size and never empty. A fault that left the data
    as it found it would have a file asking for a tenth of its packets
    corrupted quietly get fewer. A packet of one byte is the exception to
    truncation: there is no length both shorter than one and not empty, so it
    is sent whole, an empty packet being the dropping fault instead.

Requirement
    Jitter is waited out before a packet is sent and inside its interval,
    never added to it. A device told to send every second still sends every
    second, with the packet late within that second. Late and never early:
    early would be the simulator sending sooner than its own configuration
    asked for.

Requirement
    A device that has gone silent keeps its link open. That is what makes it
    worth simulating separately from one that closed: a wedged instrument
    looks to the handler exactly like a healthy link carrying nothing.

Requirement
    A device that hangs up listens again. The handler has to reconnect, which
    is the path being exercised, and a device gone for the rest of the run
    would exercise it once at most.

Requirement
    The simulator refuses a fault the device could not have. Only a stream
    has a connection to close, so ``close_after`` is refused for every other
    type; only a triggered device is asked for anything, so
    ``ignore_trigger_percent`` is refused for a periodic one. Either would
    otherwise sit in the file looking as though it governed something.

Requirement
    A device starting with any fault set says so once, in a line of log. A
    run whose device was dropping a tenth of its packets should not have to
    be guessed at from the results afterwards.

Matching
--------
The two files are joined by name, not by position: the order of one file has no
bearing on the other, and a data handler's id is not a row number.

Requirement
    A simulated device names a data handler of the tcspecial configuration
    file. A name matching no data handler is an error, because a line that
    matched nothing would otherwise be indistinguishable from a misspelled
    name.

Requirement
    Every data handler of the tcspecial configuration file has a simulated
    device naming it. A handler nothing names is an error, because the
    simulator would otherwise start with a device that never produces
    anything.

Requirement
    A name is defined once in a file. Two groups or two simulated devices
    sharing a name is an error rather than one silently shadowing the other,
    and as in the tcspecial configuration the rule reaches no further than the
    file: a simulator file names the devices of the set it belongs to, and
    two sets may name their devices alike. Two configurations sharing one
    simulator file are one set, and name theirs apart.

Requirement
    A word that is not a setting is an error, in a device, in a group, and in
    the file's own sections. A misspelled setting that was ignored would have
    the simulator do something other than what the file asked for and say
    nothing: a device asked through a misspelling to drop a tenth of its
    packets drops none, and looks exactly like one that was never asked. A
    group is where such a word hides best, being read once and applying to
    every device that names it.

Requirement
    A group is named by a simulated device. A group no device names is an
    error rather than a group with no effect, for the same reason a tcspecial
    configuration's unnamed group is: it is also what a misspelled group name
    looks like. As there, the error is reported from the device's end.

Example
-------
This is the shipped ``examples/thermostat/thermostat-sim.yaml``, a link to
``examples/thermostat-common/thermostat-sim.yaml``, which thermostat-yamcs's
simulator file is a link to too. It simulates the three sensors and the
two heaters' switches of ``thermostat.ytcs``, joined to its world: one zone
with two heaters of its own.

The three sensors are read together and so share a group, which carries
their rate and the terminal they report; the zone is what makes three
sensors agree about a temperature, each from a place of its own on it. Each
heater's switch drives the zone's ``heater_1`` or ``heater_2``, which adds
that heater's power to the zone's heat while the vehicle has it on. Every one
of them is reached over UDP at its ``sim_address``, where tcs-sim answers, so
no dummy device is needed. Shortened:

.. code-block:: yaml

   description: Simulator settings for the devices of thermostat.ytcs and
     thermostat-yamcs.ytcs

   world:
     ambient_temp: "288.15 K"
     physical:
       components:
         - type thermal_mass:
             - component: zone
               capacity: "20 J/K"
               heater_1_power: "4 W"
               heater_2_power: "4 W"
               time_constant: "50 s"

   simulated_device_groups:
     - group: zone_temps
       connects: zone.temperature
       packet_interval: 1 s
       simulate: true

   simulated_devices:
     - type gpio_inout:
         - manufacturer ti:
             - part tps2553-1:
                 - device: gpio-out-tmass1
                   connects: zone.heater_1
                   simulate: true
                 - device: gpio-out-tmass2
                   connects: zone.heater_2
                   simulate: true

     - type i2c_tmass:
         - manufacturer ti:
             - part tmp117:
                 - device: temp_1
                   group: zone_temps
                 - device: temp_2
                   group: zone_temps
                   offset: +0.2 K

     - type spi_tmass:
         - manufacturer ti:
             - part lm71:
                 - device: temp_3
                   group: zone_temps
                   offset: -0.3 K

The tcs-sim program
===================
Tcs-sim is a GUI simulating the devices. It reads two files. The
first is the configuration, named by the ``SIM_DEVICE_CONFIG_PATH``
environment variable when that is set, which says which devices exist, how
each is reached, and how big its packets are. What simulating them takes
comes from the simulator file beside it, named by ``DEVICE_SIM_YAML``; see
`Simulator Configuration Files`_.

Several configurations can be simulated together, in one world: two
tcspecials on one vehicle, each with its own configuration, whose devices
read one physical model. tcs-sim is then given every configuration, and one
simulator file they share, named by ``--simulator=FILE`` or
``DEVICE_SIM_YAML``, since it is beside none of them:

.. code-block:: console

   $ tcs-sim --simulator=lander-sim.yaml \
       lander-a.ytcs lander-b.ytcs

Requirement
    A simulator file shared by several configurations simulates each device
    it names as a device of exactly one of them. A name that is a device of
    none, or of more than one, is refused: tcs-sim keeps each device --
    its panel, its settings, what it is to the world -- by its name, and two
    devices of one name would be one. Each configuration is verified on its
    own, without the simulator file, which would find the others' devices
    in it unknown; the file is held to the set of them as tcs-sim reads it.

Requirement
    The configuration a simulator says it is set up for, in its readiness
    answers, is the digest of the one configuration it was given, as
    always, or for several the digest of their digests in the order they
    were given. A harness waiting for it with ``--wait`` gives the same files
    in the same order.

Requirement
    A tcspecial configuration file describes devices and says nothing about
    simulating them. How often a device produces a packet, and how a packet is
    divided into segments, are properties of a simulation rather than of a
    device, and are stated in the simulator configuration file.

The two are joined by name: a simulated device names the data handler it stands
in for. Neither file is read in the order of the other.

Requirement
    Every simulated device names a data handler of the tcspecial
    configuration. A name that matches none is reported rather than simulated
    around, because a misspelled name is otherwise indistinguishable from a
    device deliberately left out.

Requirement
    A data handler the simulator file does not name is not simulated, and
    whether a run may have one is for the simulation mode to say: under
    ``all`` every device must be a simulated or dummy device, and under
    ``none`` tcs-sim does
    not run. See `Simulation Modes <tcspecial-design.html#simulation-modes>`__. Every handler was once required to be
    named, which left no way to write a configuration that is part hardware
    and part simulation.

Colours
-------

tcs-sim's colours are tcs-ui's, which every TCS window shares
(``tcs-ui/ui/colors.slint``), in the theme the person chooses, light, dark
or high contrast: see the requirement in `the tcspecial design
<tcspecial-design.html#themes>`__.

Requirement
    Red is kept for what is safety-critical, as IEC 60073 and EN 60204-1 keep
    it on machinery's indicators and controls, and ISO 3864 on safety signs,
    for danger, emergency and stop, and tcs-sim shows none: what goes wrong in
    a simulation is not a vehicle's danger. An error, something that must be
    put right, is orange (tcs-ui's ``Colors.error``), and a concern, something
    that might be wrong and might be meant, yellow (``Colors.concern``); words
    in them are set in the same hues darkened until they read on white
    (``Colors.error-text`` and ``Colors.concern-text``). No colour is ever the
    only sign: each goes with words, a shape or a line. The lander's "close" is
    a concern and its "too fast" an error (see the lander design). Its fireball
    is drawn as fire, in vermillion, orange and yellow, which is a picture and
    not a status. The joystick's beckoning square and ring flash in
    the same orange as an error: an invitation to take the controls, which
    its words say, never a status.

Which Types Can Be Simulated
----------------------------
A simulated device has to be whatever is at the far end of its handler's
endpoint, and the types of endpoint are not equally easy to be. The
``can``, ``iio``, ``rpmsg`` and GPIO types are covered where each of them
is: a CAN bus of peers, a sensor's buffer, a channel to another core and a set
of discrete lines.

Requirement
    A synchronous line is the one type nothing can simulate at its own
    endpoint. Every other type has a dummy device in the kernel to be --
    ``vcan``, ``i2c-stub``, ``gpio-sim``, ``iio_dummy`` -- or a
    pseudo-terminal to be simulated on, and generic HDLC has nothing: there
    is no virtual HDLC interface, so such a device needs a card. One whose
    node gives a ``sim_address`` is simulated over UDP there (see `Saying
    Which Devices Are Simulated <tcspecial-design.html#saying-which-devices-are-simulated>`__); one that gives none is refused where
    the simulator is asked to simulate it, naming the interface and what a
    card would be, rather than becoming a device that looks simulated and
    is not.

Requirement
    Where there is no Linux -- in a web page -- tcs-sim simulates the
    devices it can reach over UDP or TCP, and GPIO lines over UDP, and says
    of every other device that it needs one of Linux's devices, as a
    device it cannot simulate is reported. Each simulation that needs Linux
    has, on every other platform, a stand-in of the same name
    (``tcs-sim/src/node/device/absent.rs``), so that code every platform
    builds never asks which platform it is on: a call marked Linux-only in
    one place and not in another once broke the page's build, unseen until
    the page was next built. A test holds each stand-in to the signature of
    what it stands in for, and ``make wasm-check``, part of ``make check``,
    checks what the page builds. What that is -- the crates, and tcspecial's
    node types -- the Makefile states, and ``make wasm-crates`` holds it to
    tcswebasm's ``Cargo.toml`` where a checkout of tcswebasm is beside this
    one.

Not implemented: how a device of these types is reached is to move from the
configuration's ``sim_address`` into the simulator file, as `How a Simulated
Device Is Reached <tcspecial-design.html#how-a-simulated-device-is-reached>`__
says. When it does:

Requirement
    Tcs-sim makes each simulated device's endpoint the way its ``reach``
    says, from the settings under that way: it binds the ``sim_address``
    under ``simulated``, makes its pseudo-terminal and the link to it at the
    ``path`` under ``pty``, or opens the dummy device at the ``path`` under
    ``dummy``. It checks the settings of the ways not chosen but makes
    nothing for them, so a run never has two endpoints for one device.

An ``evdev`` device's dummy device, `Evdev Devices: a Joystick
<tcspecial-design.html#evdev-devices-a-joystick>`__, is built: one whose
node gives a ``sim_address`` is simulated there, sending its readings,
four bytes an axis; one that gives none is played on an event device
tcs-sim makes.

Requirement
    The dummy device of an ``evdev`` device is an event device tcs-sim
    makes through the kernel's ``uinput``, one for each component of the
    physical model the devices read, named ``tcs-sim`` and the
    component's name, with every axis and range those devices' ``axes``
    give, and one of its own, named ``tcs-sim`` and the device's name, for
    a device joined to nothing. Two devices that read one axis of one
    event device must read it alike, with one range and joined to one
    terminal; two that differ are refused, naming both
    (``tcsprotocol::node::device::evdev::planned``). A name longer than
    ``uinput``'s 79 bytes is refused, naming the device.
    It lives while tcs-sim holds it open, so tcs-sim makes it as its first
    device starts, waits until udev has given it to the user, links the
    node's ``path`` to the event device the kernel gave it, as it links a
    pseudo-terminal, and removes the link as the device stops, where the
    link still leads there. Each packet interval it sets the device's
    axes, as one report: each to the terminal it is joined to, scaled from
    minus one and one to the axis's range and held within it, or, for a
    device joined to nothing, to a random value in the axis's range, as
    every device joined to nothing sends random bytes.

Requirement
    An ``evdev`` device's ``connects`` joins each axis, by its Linux name,
    to a ratio output, ``{ ABS_X: joystick_3_4.x, ABS_Y: joystick_3_4.y }``;
    a device of one axis may name its one terminal alone. Every axis is
    joined, each once, and all to one component, the event device's; a
    terminal in another unit, an axis the node does not read, one left
    unjoined, two components and a sensor's errors are refused, saying
    what to write. A device at a ``sim_address`` is joined the same way,
    and sends each axis as the dummy device would hold it.

    **Built** (2026-12-17): ``tcs_sim::node::device::evdev``,
    ``tcsprotocol::sim_config``'s ``Attached::Axes``, and
    ``tcsprotocol::node::device::evdev::planned``; run in a virtual
    machine by ``make kernel-dummies-test``, two devices reading one
    joystick.

Requirement
    An event device is judged a dummy device where its sysfs entry is under
    ``/sys/devices/virtual/input`` and its name begins ``tcs-sim``. A
    virtual input device of anything else, such as a remote-desktop
    program's, is judged hardware: it is not tcs-sim's to drive.

Requirement
    ``/dev/uinput`` and the event devices it makes are root's, so tcs-helpers'
    ``bin/mkuinput`` gives them to the user who runs it, until the next boot: it
    lets that user write ``/dev/uinput``, and adds a udev rule, under
    ``/run/udev``, giving that user the event devices named ``tcs-sim``.
    tcs-helpers' ``bin/mk-kernel-dummies`` runs it with the others, and
    ``bin/rmuinput`` takes it away. Where it has not been run, tcs-sim refuses
    the device, naming the script.

    **Built** (2026-12-03), the scripts: tcs-helpers' ``bin/mkuinput`` and
    ``bin/rmuinput``, which share the rule's path in ``bin/uinput-rule``;
    (2026-12-17) tcs-sim's refusal, which names the script.

Were the lander's two tcspecials to read its joystick as an event device
-- they read it over UDP today -- ``lander-a`` would read its ``ABS_X``
and ``lander-b`` its ``ABS_Y``. An event device may be opened by any
number of readers, so both devices' paths would lead to one event device,
``tcs-sim joystick_3_4``, which tcs-sim makes once for the two.

Requirement
    A simulated device of a network endpoint is a socket of the configured
    protocol, for all four of them. A stream device listens; a datagram
    device sends to where the handler waits.

The four divide in two, and which end binds divides with them. A TCP or
Unix-stream device listens at the configured address and the handler connects
to it. A UDP or Unix-datagram device that is read and not asked sends first,
so the handler binds that address and the device reaches out to it; one that
is asked or driven is spoken to first, so it binds the address and the
handler reaches out.

Requirement
    A Unix-domain socket's address is a path, which outlives the process that
    bound it, so what is already at that path is looked at before binding. A
    socket nothing answers was left by a run that was killed rather than
    stopped and is replaced; a socket something answers belongs to something
    running and is left alone, with what is there reported; anything that is
    not a socket is left alone too.

Requirement
    A simulated Unix-datagram device binds a path of its own, beside the
    handler's, so that the handler can answer it. A datagram socket with no
    path of its own cannot be sent to, where a UDP one gets an address for
    nothing from its port. The path is derived from the handler's rather than
    configured, since nothing need name it: the handler learns where its
    device is from the first datagram, as it does over UDP.

Requirement
    A simulated device of a device-file endpoint produces data and counts
    it. Tcspecial opens and reads the device file itself, so there is
    nothing for the simulator to write to and the pacing is the whole of the
    behaviour.

Requirement
    A simulated device of a serial endpoint is a pseudo-terminal. Its slave
    is a device file with a line discipline behind it, so the handler opens it,
    sets it to the rate and framing its configuration gives, and reads and
    writes it as it would a real port; the simulator holds the master.

A pty is a line in every respect but the one it cannot be: the kernel accepts
a data rate and ignores it, so bytes cross at memory speed whatever the
configuration says. A simulated line therefore exercises the handler's reading,
its writing and the terms it sets, and says nothing about whether the rate is
one the cable would carry.

Requirement
    The path the handler was told to open is made a symbolic link to the pty's
    slave for as long as the simulated device runs, the slave's own name being
    the kernel's to choose. The link is removed when the device stops.

Requirement
    A path that is anything other than a link the simulator itself made is left
    alone, and what is there is reported. A simulator that unlinked
    ``/dev/ttyS0`` to simulate it would be worse than one that could not,
    and a tcspecial configuration meant for simulation can name a path the
    simulator may create.

Requirement
    A simulated device of an I2C endpoint is a chip of the kernel's
    ``i2c-stub``. That adapter's chips are a bank of registers in memory and
    every master on the bus reads and writes the same bank, so the bank is the
    device: the simulator writes packets into it and the handler reads them
    out.

Nothing in user space can answer an address on a bus, which is why this is the
one type of simulated device that is not the far end of anything. It has two
consequences worth stating.

The first is that a bus is a register and not a stream. Bytes do not queue: a
handler reads whatever is in the register now, so it may read one packet twice
or miss one altogether, depending on how its reading falls against the packet
interval. That is also true of a real sensor read over a bus, and is why a
device link over a bus is a different thing from one over a line.

The second is that the simulator does not create the bus. ``i2c-stub`` is a
kernel module, loading it needs root, and the addresses its chips answer at are
fixed when it is loaded.

Requirement
    The simulator finds a stub bus by name among the kernel's adapters, since
    their numbers are assigned as they are found and a tcspecial configuration
    cannot know which number the stub will have. With none loaded, or with no
    chip at the configured address, what is reported is the command that would
    put it there.

Requirement
    A handler asks the adapter behind its bus what transfers it can do, and
    uses raw I2C where that is offered and SMBus block transfers to a single
    register where it is not. ``i2c-stub`` has no raw transfer at all -- a
    plain read of it fails -- so a handler that assumed raw transfers could
    talk to real hardware and never to a simulated bus.

A block transfer carries at most thirty-two bytes, so a segment of a packet on
a bus is capped at that: the packet size is a property of the device and the
thirty-two is a property of SMBus, and the smaller of the two wins without the
file being refused.

Requirement
    A simulated device of a SPI endpoint is a pseudo-terminal, as a serial
    one is, and carries a peripheral's bytes and none of its clocking.

This is the weakest of the simulated devices and the one place the simulator is
openly not the thing it simulates. Nothing emulates a SPI peripheral: a
peripheral is what a controller clocks, and nothing in user space can be
clocked. What a pty offers is the bytes -- a packet, in its segments, at its
pace -- and no clock, no mode, no chip select and no word width.

Requirement
    A handler takes a terminal at the end of a SPI path as a simulated
    peripheral: it carries bytes on it, says once in the log that it is doing
    so, and does not apply the configured clocking to it, there being nothing
    to apply it to. Anything else that is not a spidev node is refused.

The narrowness is the point. A terminal is what a simulated device is, and a
handler
that accepted any node it could open would open a wrongly configured path
confidently -- which is the fault the types were separated to prevent.

What such a link tests is a handler's reading and writing of a peripheral and
the pacing of a device that produces data in blocks. What it cannot test is
whether the peripheral would stand being clocked that way, which is a question
for the peripheral.

So every type of endpoint, and every protocol of the network type, can be
simulated. The simulated devices are not all of one quality, and that is the
thing to keep in view rather than the coverage: a socket is a socket and a pty
is a line in all but its rate, while a bus is a register bank that every master
shares and a SPI peripheral is a pty with no clock behind it. Each type's own
file says which it is.

Requirement
    A handler opens a device's file with ``O_NOCTTY``. A device that is a
    terminal -- a real serial port, or a pty simulating one -- otherwise
    becomes the controlling terminal of the process that opened it, and then a
    read from a background process group stops the handler with ``SIGTTIN``
    and a hangup kills it with ``SIGHUP``, for reasons that have nothing to do
    with the device.

The window is built from the two files. Nothing in the GUI names a device or
fixes how many there are, so a device added to or removed from the files adds
or removes a panel.

Each device occupies a portion of the window, displaying its name, configuration,
and statistics. It also displays when a packet last went each way.

Requirement
    A panel shows the time of the last packet sent and the time of the last
    packet received, and the head of each. A count says how much has moved
    since the device started, and only a time says whether any of it is
    moving now: a device stopped ten minutes ago and one sending every
    second look identical by their counts a moment after either is looked at.
    The bytes are what say the traffic is the traffic that was expected
    rather than merely traffic.

Requirement
    The time is taken when the packet moves, not when the window next looks.
    A time stamped by the refresh would creep forward on a device that had
    stopped sending, which is the fault tcs-moc's samples avoid for the same
    reason.

Requirement
    A device counts a packet and times it in one operation, so a count
    cannot move without the time moving with it.

Requirement
    A direction nothing has gone in shows ``--:--:--``, as tcs-moc's panels do.
    A device that has sent nothing has no time to show, which is a different
    thing from one that sent something at midnight.

Requirement
    A panel shows a line for a direction only where that direction can carry
    something. A simulated device that only sends of its own accord is never
    spoken to, so tcs-sim shows it no received line, where one that answers
    requests, or that its configuration links something aboard to drive, is
    shown one, with what reached it; a handler whose device
    sends of its own accord is never asked anything, so tcs-moc shows it no
    sent line. Either would otherwise read the same from the first packet of
    a run to the last, which is a row of a panel spent saying that nothing
    can happen there.

Requirement
    The line stays and the items on it go. Every panel is then the same shape,
    and the rows below do not move from one panel to the next -- a grid of
    ragged panels is harder to read across than a grid with a blank line in
    it.

Requirement
    Every panel of a row is the same width, whatever type of device it is
    for.

The items go by their text going empty rather than by each of them being
conditional, and that is the whole of why. A layout whose children come and go
is measured differently from one whose children are always there: with the
three texts of tcs-moc's sent line behind an ``if``, the two devices of set 2
came out 196 and 458 pixels wide -- the triggered one taking every pixel of
slack in the row and the other sitting at its minimum, which says nothing
about either device and reads as a window that has gone wrong. Empty text
draws nothing, so the line still shows no label and no reading. A test
measures the widths of a mixed row and of a row of each type alone.

Requirement
    A device keeps the same sample of a transfer that a data handler keeps:
    the time, the head of the data, and the whole length. The two programs
    show the one transfer from opposite ends of a link, so a device keeping
    something else would have the two panels disagree about what moved.

Requirement
    Both programs show a time and a sample the same way: the time of day, in
    UTC, with the date and the fraction of a second dropped, and the bytes as
    hex pairs with an ellipsis where the transfer was longer than the sample.
    Tcs-moc's panels and tcs-sim's are read side by side while a link is being
    watched, so one of them showing local time would make a transfer look an
    hour old, and a byte written differently would look like a difference in
    the data. The formatting is one function both call.

A device's packet and segment sizes and its two intervals are not shown on
its panel, nor changed there: they are the simulator configuration's, read
once.

Requirement
    The panel shows what a device is doing, not how it is set up. The four
    boxes it had, for the packet and segment sizes and intervals, made each
    panel half as wide again and two rows taller, and were changed so seldom
    while a run went on that the file was the place for them.

Requirement
    A segment is a piece of a packet, so a simulator configuration stating a
    segment larger than the packet it is given is refused as it is read, by
    the one rule tcs-sim and tcs-verify both read it by, naming the device.
    Equal is the ordinary case -- a packet sent in one segment, which is
    what a simulator file stating no segment size asks for.

Each panel has two buttons: one that starts and stops the device, and one
that shows the whole of what the two files said about it.

Requirement
    The button that starts and stops a device is labelled with what pressing
    it will do. A device that is sending offers ``Disable``, which stops it;
    a device that is not offers ``Enable``, which starts it. There were two
    buttons, Start and Stop, and either was pressable whatever the device was
    doing: a Stop on a device that was not sending did nothing and read as
    though it had.

Requirement
    One button here where the MOC's panels have two, because a press in this
    window is the act itself: it starts or stops a device in this same
    program, so it cannot be lost and there is never a reason to make it
    twice. The status the label is built from is this program's own knowledge
    of its own device, so the press it offers is the press that is wanted.
    The MOC presses across a link to a spacecraft, where a command may not
    arrive and may have to be sent again; see the MOC's panels for why that
    takes two buttons.

Requirement
    Both windows label those two presses the same way. ``Enable`` and
    ``Disable`` in the MOC's panels and in the simulator's, so that one state
    is said one way in the two windows an operator reads side by side. The
    simulator said ``Send`` and ``Silent`` -- the device's own words, the
    device being the thing that sends -- which read well in one window alone
    and left the reader of both translating.

Requirement
    Which way a press goes is decided by the status the label was made from.
    The window builds the label and the program decides what to do, so the two
    are checked against each other: a button that offered one thing and did
    the other would be worse than either button alone.

Requirement
    A device starts disabled unless its simulator file's ``enable`` is
    ``true``, its own or its group's, a device's own overriding the group's:
    ``enable: true`` in YAML and ``<enable value="true"/>`` in XML. Then it
    starts as though its ``Enable`` had been pressed. Disabled is the
    default, so that a simulator never starts sending what nobody asked for,
    and a run that wants a device sending from the start says which in the
    file it is run with rather than in a flag for every device at once.
    ``--sending`` still starts every device. ``enable`` is the simulator's
    alone: tcspecial never reads the simulator file, and a configuration
    that flies says nothing of what a simulator does.

Requirement
    A device that failed to start offers ``Enable`` again. It is not
    sending, which is what its status says, and the useful thing to offer is
    the start that failed rather than a stop of something that never began.

Requirement
    For a part the vehicle drives -- a heater -- the same button is the
    part's power. Disabled, it is unpowered, or has failed, and stays off
    whatever the vehicle or a thermostat tcs-sim simulates decides: it
    gives the world nothing. What it is sent meanwhile is kept, the latest
    replacing the one before, and ``Enable`` applies that at once, because
    the vehicle sends a decision only when it changes and a heater waiting
    for the next one would sit cold through a whole band. One button and not
    a second control: a heater sends nothing, so its button had nothing else
    to mean. Nothing aboard changes, and the ground sees a disabled heater
    only through the temperature, which is the point of being able to
    disable one.

Requirement
    A heater's panel says what it is doing in words -- ``heating``,
    ``off``, or ``disabled, so off`` -- on the line where another device's
    says what it last sent, a heater sending nothing. Words, so that the
    state is never told by a colour alone.

Requirement
    The words follow the name of the heater the panel switches, so that no
    two panels say the same thing of different heaters. A switch joined to
    a ``heater`` component's ``on`` names the component, ``heater_1:
    heating``; one joined to a thermal mass's own ``heater_1`` or
    ``heater_2`` names the mass and the input, ``zone.heater_2: off``. The
    thermostat example's two switches both named the zone they are joined
    to, and said ``on`` rather than ``heating``, so that its two heaters'
    panels read ``zone: on`` alike.

Requirement
    A row of text in a panel is the height of its text, which is the window's
    type. Rows told a height of their own, fourteen and eighteen pixels in
    type of twelve points, cut off every descender and underscore --
    ``temp_1`` read ``temp 1`` -- and left the packet count half under the
    next row of panels.

Requirement
    Each panel has a button that shows every parameter read from the two
    configuration files for that device, in both programs. What a panel has
    room for is a name, a size and what has moved; a configuration set says a
    good deal more than that -- a trigger, a line rate, a slave address, a
    clock mode, a fault -- and until this there was nowhere to see it but the
    files themselves, which is no use for telling what the program actually
    read.

Requirement
    That button is labelled ``Configuration`` in both programs and sits to the
    right of the button that starts and stops the device. The press a panel
    is opened to make comes first, and one word for one button means an
    operator reading the two windows side by side is not told that a ``Config``
    and a ``Configuration`` are the same thing. The MOC's was abbreviated while
    its panel was narrower than the word; the panel is wider now, which is
    what that cost.

Requirement
    Both halves are shown and each is said to come from the file it came from.
    One is flight configuration, which tcspecial serves and the ground
    controls; the other is how a simulated device behaves and reaches no
    spacecraft at
    all. A list that mixed them would have someone reading a drop percentage
    as something a device does.

Requirement
    Nothing shown is a measurement. What a device has done is on the panel
    itself, and a list that mixed the two would leave no way to tell a
    configured value from an observed one.

Requirement
    What it shows scrolls, so the foot of a list longer than the popup --
    where the faults are -- can be reached.

Requirement
    Only the attributes of the device's own type are shown, and only the
    faults that were asked for. A device has no protocol and a bus no port;
    six faults of nought say less about a device than the one that was set.

Requirement
    A value the files did not state is shown as what the program will use
    instead, said to be that rather than passed off as a statement. A handler
    with no OC address says it cannot be started, since that is what the
    absence means.

Requirement
    Both programs describe a device with one function. They show the same
    configuration set from opposite ends of a link, so two descriptions would
    be two things to keep in step and a difference between them would read as
    a difference in the configuration.

Requirement
    Tcs-moc reads the simulator configuration to show it, and does not require
    it. The MOC controls devices and simulates nothing, so a simulator file
    that is missing, unreadable, or written for another tcspecial configuration
    costs it that half of what a panel can show and nothing else; it says so
    once on the way past, and the panel says so where the parameters are shown.
    It also reads it to say what a source arrives with as tcs-sim says it
    was sent: where the source's simulated device is joined to a terminal
    with words of its own -- a decision, said ``landed`` or ``not landed``,
    and a lander's ratings -- both programs say it by that terminal's
    ``Terminal::said``, in ``tcsprotocol``, the one place it is decided.

The panels are laid out in a grid whose shape follows from how many there are.
A row is filled before another is started under it, three panels across, which
is the rule tcs-moc follows and for the same reasons given there.

It replaced one that kept the window wider than tall and chose the shape
nearest square among those that were. The claim here used to be that the two
rules came to the same thing for the counts the shipped sets have. They did
not: five devices went into two columns and three rows, because a 680x620
window is squarer than a 1062x476 one, so the set went down the window instead
of across it. Squareness was never the thing wanted either -- it was a proxy
for a window that fits a screen, and a column count says that directly.

How many columns there are is worked out in the window rather than handed over
by Rust, from the width the window has at the time, so dragging a window wider
reflows the grid into the room that appeared. Rust opens the window wide enough
for the columns the device count calls for, and because it opens it at exactly
that many panels' width plus the chrome, the window arrives at the same count.

A panel is as wide as the widest of the window's devices wants: its heading,
what the device is -- sensor, actuator, or sensor/actuator where it is both
or cannot be told, as ``tcsprotocol::graph::role`` says -- and its name and
number, is the one line it does not end with an ellipsis. With panels at
their narrowest, four devices give a row of three and a row of one in a
659x478 window; their names make it wider. The size is the one ``window_size`` gives, which a test reads out
of this document so that the number here cannot quietly stop being the one the
program opens at.

More Simulated and Dummy Devices
================================
Not implemented: this is the design, for review. tcspecial's side of each
type is in `Audio, Clock and Radio Devices
<tcspecial-design.html#audio-clock-and-radio-devices>`__, but for the
camera's and the Bluetooth sensor's, which are built, as `V4l2 Devices: a
Camera <tcspecial-design.html#v4l2-devices-a-camera>`__ and `Bluetooth
Devices: a Sensor's Characteristic
<tcspecial-design.html#bluetooth-devices-a-sensor-s-characteristic>`__.

Five types have both a simulated device, where tcs-sim answers over UDP,
and a dummy device, where tcspecial opens the kernel's device as it opens
the hardware and tcs-sim works its other side. As for every type, the
simulator file's ``reach`` chooses, and the dummy device is the better
test.

Requirement
    Each dummy device's script follows tcs-helpers' ``bin/mki2c``: it needs root
    once, gives what it makes to the user who ran it, leaves nothing after a
    reboot, and has an ``rm`` script that takes it away. tcs-helpers'
    ``bin/mk-kernel-dummies`` makes any of them by name, and checks the kernel
    has every module first.

Requirement
    Each dummy device is judged a dummy device by what the kernel says made
    it, given for each type below, and never by its path or number.

**Audio**

Requirement
    Over UDP, each datagram is one period of frames: tcs-sim sends what a
    capturing device captures, and takes what a playing one plays.

Requirement
    The dummy device is a card of ``snd-aloop``, which ``bin/mkaloop``
    loads. Its two devices are joined: what is played on one is captured
    from the other, at the same subdevice. tcspecial opens one device and
    tcs-sim the other, so tcs-sim plays what a capturing node hears and
    captures what a playing one sends. The card is judged a dummy device
    where its driver is ``snd_aloop``.

**A camera**

Its tcspecial side is built: the ``v4l2`` node type. Its frames are at
most 32 KiB, so over UDP a frame is one datagram, as the frame it is, and
needs no numbering. Its dummy device is a ``vivid`` camera, which
tcs-helpers' ``bin/mkv4l2`` loads and which shows ``vivid``'s own test
pattern; tcs-sim does not drive it yet, and a simulator file that
simulates a camera must give it a ``sim_address``. What follows is the
design of tcs-sim's driving it, not built.

Requirement
    The dummy device is a ``vivid`` device, loaded with one video output
    and one video capture, and with its Loop Video control on, so that what is written to the output is what the capture
    gives, on the conditions ``vivid``'s documentation states. tcs-sim
    writes each frame to the output and tcspecial captures it. The device
    is judged a dummy device where ``VIDIOC_QUERYCAP`` names its driver
    ``vivid``.

Without its loop, ``vivid`` makes test patterns of its own, which no
simulator file can decide and no physical model drive. With it, tcs-sim
chooses every frame, as it chooses every other device's bytes.

**A clock**

Requirement
    Over UDP, a read is ``1`` and is answered with the time, as a reading
    is; a set is ``0`` and the time, and is not answered. The clock tcs-sim
    keeps runs at the rate of its ``drift``, a setting in parts per million
    such as ``"+20 ppm"``, so that a vehicle's correcting of its clock can
    be watched.

Requirement
    The dummy device is a clock of ``rtc-test``, which ``bin/mkrtc``
    loads. It keeps the host's time plus an offset that a set changes.
    tcs-sim works ``drift`` into it by setting it, once a second, to the
    time the drift has reached, from the offset the vehicle last set, which
    tcs-sim reads back first, as it reads back a stub's registers. The
    clock is judged a dummy device where its driver is ``rtc-test``.

**Wi-Fi**

Requirement
    Over UDP, tcs-sim sends each reading, joined or not, signal and rate,
    from the terminals of the physical model the device ``connects``.

Requirement
    The dummy device is a pair of ``mac80211_hwsim`` radios, which
    ``bin/mkhwsim`` loads: one is the vehicle's interface, and the other an
    access point, run by ``hostapd``. tcs-sim takes the radios' medium, as
    ``wmediumd`` does, by registering with ``mac80211_hwsim`` over generic
    netlink, so every frame passes through it: it gives each frame the
    signal the physical model says, and drops the frames the model says
    are lost. tcspecial reads the link through nl80211, as on the vehicle.
    The interface is judged a dummy device where its driver is
    ``mac80211_hwsim``.

**Bluetooth**

Its tcspecial side is built: the ``bluetooth`` node type. Over UDP each
datagram is the characteristic's whole value, as for any device reached
at a ``sim_address``: tcs-sim sends readings, which a node that reads
takes on its schedule and a notified node as they arrive, and takes what
tcspecial writes. It has no dummy device yet, and a simulator file that
simulates one must give it a ``sim_address``. What follows is the design
of its dummy device, not built.

Requirement
    The dummy device is a controller tcs-sim makes through ``hci_vhci``,
    which ``bin/mkvhci`` lets it open. tcs-sim is then both the controller
    and the sensor at the other end of its radio: it answers the commands
    the kernel sends a controller, as the kernel's own Bluetooth tests'
    emulator does, and serves the sensor's attributes. The controller
    lives while tcs-sim holds it open. It is judged a dummy device where
    its bus is ``VIRTUAL``.

This is the largest of these: a controller is a long protocol, and it is
built last.

**Used as they are**

Some of the kernel's dummy devices need nothing new. They are used through
their usual kernel interfaces, as the hardware is, and only the path
changes:

* ``softdog``, a watchdog at ``/dev/watchdog``. It must be loaded with
  ``soft_noboot=1``, so that a missed pet is logged rather than a reboot
  of the desk machine.
* ``nandsim`` and ``mtdram``, flash at ``/dev/mtdN``, and ``null_blk``
  and ``brd``, disks at ``/dev/nullb0`` and ``/dev/ram0``: storage that
  can be filled, worn or made to fail, ``nandsim`` with bad blocks and
  ``null_blk`` with errors and delays.
* ``dummy_hcd`` with ``raw_gadget``, a USB host and a device behind it:
  a USB serial sensor then appears as ``/dev/ttyACM0`` through the
  kernel's real driver, which a ``serial`` device opens as it would the
  hardware. A vendor-specific device played on it is a ``usb`` node's
  dummy device, which ``tcspecial/tests/kernel-dummies.rs`` plays, and
  tcs-sim plays one for a ``usb`` device with no ``sim_address`` (see
  `Usb Devices: a Vendor-Specific Device
  <tcspecial-design.html#usb-devices-a-vendor-specific-device>`__, and
  the requirement below).

Requirement
    A ``usb`` device with no ``sim_address`` is played through
    ``raw_gadget`` on ``dummy_hcd``, with the node's vendor and product
    IDs, its serial number, ``tcs-sim`` where it gives none, the device's
    name for its product string, and a bulk endpoint of 512 bytes a packet
    for each of its ``in_endpoint`` and ``out_endpoint``, on one
    vendor-specific interface. tcs-sim waits until the host has configured
    it and udev has given its usbfs node to the user, by watching the
    bus's directory, before it says the device is made. Its readings go
    out on the IN endpoint, each a transfer of its own, the latest
    replacing one the vehicle has not taken yet, as a sensor's sample is;
    what the vehicle writes to the OUT endpoint reaches the world as over
    UDP. ``dummy_hcd`` has one device controller, and ``raw_gadget`` lets
    a program play one device, which stays plugged in until the program
    ends: so a run plays one, and a second with no ``sim_address`` is
    refused, naming both (``tcsprotocol::node::device::usb::one_played``);
    a device stopped stays on the bus, sending nothing. Where tcs-helpers'
    ``bin/mkusb`` has not been run, tcs-sim refuses the device, naming the
    script.

    **Built** (2026-12-17): ``tcs_sim::node::device::usb``, with
    ``tcsos::linux::raw_gadget::played``, which
    ``tcspecial/tests/kernel-dummies.rs`` plays its device with too; run in
    a virtual machine by ``make kernel-dummies-test``.

Simulated Chips
===============
Partly implemented. Built: the INA226's model (``tcs_sim::node::chip``),
its statement in ``tcsprotocol::node::chip`` -- registers, measurements and
settings -- ``connects`` as a mapping, ``shunt``, the checks of
``sim_config``'s ``chipped``, and reaching the chip through ``i2c-stub``,
stepped every packet interval. Not yet: ``reach`` and the UDP simulated
device, read-once registers, and every chip but the INA226. A simulated
I2C device that is not register-mapped writes packets of made-up bytes
into register ``0`` of an ``i2c-stub`` chip, as before. ``i2c_tmass``
answers with one temperature, over UDP or through the stub.

A mapping ``connects`` is held, as every setting is, as one text:
``bus_voltage=battery.voltage, current=camera.current``, in the order
written, which ``sim_config::measured_text`` makes and ``measured_of``
takes apart.

A real chip on a bus is a set of registers. The vehicle sets some of them
up, then reads others, and what it reads depends both on the world and on
how it set the chip up. tcspecial's side of that, register-mapped
devices, is in `I2C Devices: a Bus
<tcspecial-design.html#i2c-devices-a-bus>`__. This is tcs-sim's side: a
simulated device that is a particular part, by maker and part number,
answering as that part does, as `Parts to Simulate
<simulated-parts.html>`__ asks.

A simulated chip has two parts, kept apart:

* **the chip model**: the part's registers, what writing each one does,
  and how its measurements follow from the physical model. It knows
  nothing about how it is reached.
* **how it is reached**: either a *simulated device*, ``reach: simulated``,
  where tcs-sim answers the register transfers itself over UDP, or a
  *dummy device*, ``reach: dummy``, where tcs-sim keeps the registers of
  an ``i2c-stub`` chip up to date and tcspecial reads them through the
  kernel, as it would read the real part.

One model serves both, so a chip is written once. The simulator file keeps
the settings of both ways, and its ``reach`` chooses one, as `How a
Simulated Device Is Reached
<tcspecial-design.html#how-a-simulated-device-is-reached>`__ says, so a
run moves from one to the other by changing ``reach`` alone, and the
tcspecial configuration does not change at all.

Requirement
    Which part a device is, is said by the maker and part it sits under,
    in the configuration and in the simulator file alike, which must agree,
    as `Devices by Maker and Part
    <tcspecial-design.html#devices-by-maker-and-part>`__ says. A simulated
    device under a part is simulated as that chip. The parts are stated
    once, in ``tcsprotocol::node::chip``: each part's number and maker, its
    registers and their sizes, which may be written, its commands, its
    settings and the terminals it measures. tcs-verify checks the
    configuration against that statement with the configuration alone, so
    a mistake there is found before the simulator is involved. A simulated
    register-mapped device under a part TCS has no statement for, such as
    an ``unk-`` part, is refused, told which parts tcs-sim can simulate:
    it has nothing to answer as. A simulated ``i2c`` device that is not
    register-mapped is a stream device, and is simulated as now.

Requirement
    The simulator file gives the part's settings, the things about it that
    are the board's and not the part's, such as the INA226's shunt
    resistance, and the terminals it measures. A setting the part does not
    have is refused, and so is one it needs and is not given, naming the
    device and the setting.

Requirement
    A chip's measured terminals are named in ``connects`` as a mapping, a
    terminal of the physical model for each thing the chip measures, such
    as ``connects: { bus_voltage: battery.voltage, current:
    camera.current }``. A chip that measures one thing may keep the plain
    form, ``connects: zone.temperature``. A measurement left unjoined, or
    one joined that the chip does not measure, is refused, naming both.

Requirement
    The chip model is stepped with the physical model. At each step it
    takes its terminals' values, applies the setup the vehicle has written,
    and works out its result registers by the datasheet's arithmetic,
    including its resolution and the limits it saturates at. A reading
    between two steps reads the registers of the last one, as a real
    chip's registers hold their last conversion.

Requirement
    Writing a register, or sending a command, does what the datasheet says
    it does, and a write to a read-only register changes nothing, as on the
    part. A result read before its conversion has finished reads what
    the part gives then, such as the MS5837's zero. A reset bit puts
    every register back to the part's power-on value. The part's identity
    registers, if it has them, read the maker's values, so that a driver
    that checks them before it trusts the part is run as it flies.

Requirement
    Over UDP, tcs-sim binds the ``sim_address`` under the device's
    ``simulated`` and answers each read with the register's number and
    its bytes, in the order the chip sends them, as `I2C Devices: a Bus
    <tcspecial-design.html#i2c-devices-a-bus>`__ says. It applies each
    write and each command to the model as it arrives, so the next read
    sees it.

Requirement
    Through ``i2c-stub``, tcs-sim opens the bus at the ``path`` under the
    device's ``dummy`` and writes each of the chip's registers into the
    stub chip's bank after each step, by the transfer tcspecial will read
    it with: a register of one byte as a byte, of two as a word, swapped so
    that tcspecial, which puts a word back in the part's order, reads the
    right value, and of three or more as an I2C block. The stub keeps a
    word and a byte at one register apart, so a register written by one
    transfer and read by another would read wrong; the part's statement
    gives each register's size, which settles the transfer. The stub tells nobody when a master writes it, so at each step,
    before it writes, tcs-sim first reads back the registers the chip lets
    be written, and applies to the model any that changed. A write the
    vehicle makes between two steps takes effect at the next one, so it
    is late by at most one step. tcs-sim then puts back any
    read-only register the vehicle wrote, which a real part would never
    have changed.

The stub's bank is shared memory, with nothing to say a master has used
it, so there is no other way for tcs-sim to see a write. Reading back at
each step is cheap: a chip has a handful of writable registers.

Requirement
    What a dummy device cannot show is said, not faked. The stub records
    no reads and no writes, only what the registers hold, so through it
    tcs-sim cannot see a read, nor a write of a value already there. A
    part's behaviour that depends on either is simulated over UDP only:
    a flag that clears when it is read, such as the INA226's
    conversion-ready flag; a conversion that a write starts, such as its
    triggered modes; and a command, which on the stub only moves its
    pointer, such as the MS5837's convert command. Through the stub, the
    flag stays set from its conversion until the next, a triggered mode
    converts once when it is chosen, and a part that converts on command
    keeps its result registers up to date as if every conversion asked for
    had just finished. Each chip's statement lists what it does differently
    through the stub, and tcs-sim says so in its log when such a chip
    starts.

Requirement
    A chip's read-once registers -- its PROM, its identity -- are answered
    from the chip model, as any register is. Where a part's values differ
    in every unit, as the MS5837's calibration constants do, the simulator
    file may give them, as the part's settings; given none, the model uses
    the example unit of the part's datasheet. Whatever check the part's
    values carry, such as the MS5837's CRC-4, the model works out from
    them, so tcspecial's check passes. A setting ``corrupt_prom: true``
    makes the check fail, so that a vehicle's handling of a bad part can be
    tried.

Requirement
    The stub is still loaded by tcs-helpers' ``bin/mki2c``, which needs root, at
    the addresses the configuration's chips use. A chip whose address is not one
    the stub was loaded with is refused, giving the command that would load it,
    as a stream device's is now.

**The INA226**

The first chip is TI's INA226, a current and power monitor across a
shunt (`datasheet <https://www.ti.com/lit/ds/symlink/ina226.pdf>`__). It
watches a cubesat's power lines, as `Parts to Simulate
<simulated-parts.html>`__ says.

Requirement
    The INA226 is ``part ina226``, under ``manufacturer ti``, with one
    setting, ``shunt``, its
    resistance, written with its unit, such as ``"2 mohm"``. It measures
    ``bus_voltage``, in volts, and ``current``, in amperes, the current
    through the shunt. Its addresses are ``0x40`` to ``0x4F``, and any
    other is refused.

Requirement
    Its registers are those of the datasheet: configuration ``00h``, shunt
    voltage ``01h``, bus voltage ``02h``, power ``03h``, current ``04h``,
    calibration ``05h``, mask/enable ``06h``, alert limit ``07h``,
    manufacturer ID ``FEh``, reading ``0x5449``, and die ID ``FFh``,
    reading ``0x2260``. All are 16 bits. ``00h``, ``05h``, ``06h`` and
    ``07h`` may be written, and the rest are read-only.

Requirement
    The shunt voltage is the current times ``shunt``, in steps of 2.5 µV
    and held within ±81.92 mV. The bus voltage is in steps of 1.25 mV and
    held within 0 to 40.96 V. The current register is the shunt voltage
    register times calibration over 2048, and the power register is the
    current register times the bus voltage register over 20000, both as
    the datasheet works them out. With calibration still zero, as the
    part starts, both read zero.

Requirement
    The configuration register's operating mode is followed: shutdown
    stops conversions, a triggered mode converts once each time the
    configuration register is written, and the continuous modes convert
    in turn. Its averaging and conversion
    times set how often the result registers change, and mask/enable's
    conversion-ready flag is set when they do. The alert pin is not
    modelled: there is no line for it to drive. The flags it would act on
    are kept in mask/enable, where a driver reads them.

A cubesat's simulator file joins the INA226 to its power model, watching
the camera's line, under the same maker and part as in the configuration,
and keeps both ways, reaching it through the stub:

.. code-block:: yaml

   # Not built yet: the design, for review.
   simulated_devices:
     - type i2c:
         - manufacturer ti:
             - part ina226:
                 - device: eps_monitor
                   shunt: "2 mohm"
                   connects:
                     bus_voltage: battery.voltage
                     current: camera.current
                   simulate: true
                   reach: dummy
                   simulated:
                     sim_address: "127.0.0.4:5300"
                   dummy:
                     path: /dev/i2c-7

``i2c_tmass`` stays as it is for now. It could become the simplest chip,
a sensor with one register, and is not changed as part of this.

See Also
========

`The TCSpecial design documents <design.html>`__
    What each of TCSpecial's design documents covers.

`The tcspecial design <tcspecial-design.html>`__
    The flight software and what the programs share: the node architecture,
    the link, fault resiliency and the requirements.

`The tcs-sim manual <tcs-sim.html>`__
    Using tcs-sim and writing its configuration.

