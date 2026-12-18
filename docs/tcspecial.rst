================
tcspecial Manual
================
.. contents:: Table of Contents
   :depth: 4
   :local:

TCS in Plain Words
==================

The problem
-----------

A spacecraft is a collection of instruments -- cameras, thermometers,
radios, motors, heaters -- that somebody on Earth has to look after from a
long way off. The instruments' readings have to reach the people
responsible for them, and those people's orders have to reach the
instruments. Neither trip is easy. At the distance of the Moon, a message
takes more than a second to arrive and as long again for any answer to
come back; the radio link drops messages and sometimes fails for hours; and
nobody can walk over and press a reset button. The software in the middle,
which carries readings down and orders up, has to keep working through all
of that, and when something does go wrong it has to say so plainly.

The readings coming down are called **telemetry**, the orders going up
**commands**, and the people and computers on the ground who send one and
receive the other the **mission operations center**. TCS is free,
open-source software for the whole of that path: aboard the vehicle, on
the ground, and on the engineer's desk where both are built and tested.
Nothing in it is specific to space. A submarine, a rover, a drone or an
instrument on a remote mountainside poses the same problem at a different
distance.

TCS is three projects, each usable on its own.

tcspecial: the relay aboard
---------------------------

**tcspecial**, the project this manual belongs to, is the program that
runs aboard. It sits between the vehicle's instruments, which it calls
*devices*, and the ground, passing readings down and commands up, and it
can work on the data as it goes: convert a raw reading into degrees, take
a vote among three thermometers so that one broken one cannot mislead
anyone, or switch on a heater when it is cold, without waiting for a
command that would take seconds to arrive.

What a particular vehicle carries, and what tcspecial does with it, is not
written into the program. It is written down in a **configuration**, a
plain text file a person can read: this sensor is on that wire, read it
once a second, send it to the ground. That file is checked thoroughly
before anything runs, so that a mistake is caught on a desk, with the
line it is on, rather than discovered in flight. The vehicle reports
which configuration it is running, so the ground always knows what it is
talking to.

tcspecial is built to survive. It runs apart from the vehicle's other
software, so a failure there cannot bring it down, and a failure in it
cannot spread. If it stops, a supervisor starts it again; if a new
configuration sent up from the ground will not run, the vehicle falls back
to the last one that did. It sends a regular heartbeat, a **beacon**, so
the ground can tell at a glance whether the vehicle is alive and whether it
has restarted. A large vehicle can run several copies, each looking after
its own instruments, so that one failing leaves the rest working.

Around it are the tools for building and testing a vehicle on an ordinary
computer:

* **tcs-sim** imitates the vehicle's hardware, so that the flight software
  can be run and tested with no instruments at all. It can simulate the
  physical too -- a room warming and cooling, a lander falling under the
  Moon's gravity -- so that what the software does has consequences.
* **tcs-moc** is a ground station for testing: it shows what the vehicle
  sends down and sends it commands.
* **tcs-cfge** is a graphical editor for configurations, and **tcs-verify**
  the checker that every program uses, so that all of them agree on what is
  wrong with a configuration and where. **tcs-conflict** says whether two
  configurations can run on one machine at once.
* **tcsmoc** is the library a real ground station is built on, in C, C++,
  Rust or Python.
* The **examples** -- a thermostat, a lunar lander flown by hand through a
  mission control system with the Moon's delay, and more -- each run with
  one command, ``tcsx``, and show the pieces working together.

tcs-xtce: one description of every message
------------------------------------------

Every reading and every command travels as a **packet**, a string of bytes
whose layout both ends must agree on exactly: which bits are the
temperature, which the time, what scale each uses. A disagreement does not
cause an error; it causes wrong numbers, which is worse. The space
industry has a standard way of writing those layouts down, **XTCE**, which
mission control systems already read.

**tcs-xtce** takes a mission's XTCE description and writes the program code
that builds and reads its packets, in C, C++, Rust and Python, so that
nobody writes that code by hand and every language agrees with every
other, to the byte. The packets carry no padding and no labels, so they
are small, which matters on a slow radio link. To make sure two programs
really were built from the same description, each can compute a short
fingerprint of it, a **digest**, which is the same whichever language
computes it; the two ends compare digests before they trust each other's
packets. tcs-xtce also has an editor for XTCE, **tcs-xtcee**, and its
runtime, **tcsxtce**, is the small library the generated code runs on,
aboard and on the ground.

tcslog: a record that survives the trip home
--------------------------------------------

A vehicle sees more than its radio can send as it happens, and what it
records has to come home over the same unreliable link. **tcslog** is the
log aboard. It writes what it is given into a series of small files,
*segments*, each of which can be sent down on its own, whenever there is
time on the link. When some segments are lost or damaged on the way, what
arrived can still be read, and the reader says exactly what is missing,
rather than losing the whole record. It uses a fixed amount of memory and
storage, decided in advance, which is what a vehicle with a fixed amount of
both needs. **tcslog-tools** reads the logs on the ground. Like tcs-xtce,
tcslog is written for C, C++, Rust and Python, and a log written from one
language reads in the others.

What holds it together
----------------------

The three projects share a few convictions:

* **Reliability comes first.** Where reliability and convenience
  conflict, reliability wins. A mistake should be refused before launch, by
  a check, rather than found after it.
* **A vehicle is described, not programmed.** What a vehicle does is a
  file that can be read, checked and compared, not code that has to be
  traced.
* **Everything runs on a desk.** Every example and every test runs on an
  ordinary Linux computer, with the hardware simulated, so that a student
  or a small team can learn it and try it before buying anything.
* **It fits what is already used.** It works with Yamcs, an open-source
  mission control system, and work is under way to fit it to NASA's core
  Flight System and JPL's F´, the frameworks most missions are built on.

TCS is an early release: it works, but it is not yet fully tested or
finished, and it has not yet flown. `Getting started
<getting-started.html>`__ installs it and runs the examples in about
fifteen minutes.

From here on
------------

The rest of this manual is for the engineer who builds a vehicle with
tcspecial: what a configuration says, every kind of device and node it
can name, how the vehicle and the ground find and trust each other, and
each example in detail. It starts, in the Introduction, with the same
ground covered again in engineering terms.

Introduction
============

.. warning::
   TCSpecial is an alpha release. It is not fully tested, it is not feature
   complete, and it is subject to rapid change. Until 1.0, any change to its
   API changes the minor version number (0.1 to 0.2), so a release that
   changes only the patch number never breaks code built against it.
   Feedback is welcome, even at this stage: open an issue at
   https://github.com/vomlehn/tcspecial/issues.

.. note::
   TCSpecial has been designed for spacecraft and ground communication with high
   latency communication links. It is just as applicable for other environments,
   such as submersibles, drones, etc. Simply translate "spacecraft" to your
   device type.

.. tip::
   **A complete example, worked step by step:** `Building a vehicle
   <building-a-vehicle.html>`__ is a document of its own that builds a small
   lunar lander's science deck in ten stages, from one device to a whole
   vehicle -- devices, computations, commands, rates, a vote, included
   files, a log aboard, a device program and the gateway. Each stage is a
   configuration that tcs-verify passes and that runs on a desk, and a test
   keeps it so. Start there to see how the pieces fit together.

TCSpecial is **telemetry and control, special**, and it is flight software. It
connects the devices aboard a vehicle -- sensors, actuators, and whatever else
arrives on an I\ :superscript:`2`\ C bus, a SPI link, a serial line, a CAN bus,
a set of discrete lines, a sensor buffer, a channel to another processor core,
a socket or a device file -- to the places their data has to reach. Some of
those places are on the ground: a network link carries telemetry to the mission
operations center, the **MOC**, and commands back. Others are aboard: software
that takes what a device produces, computes something from it, remembers what
it needs to remember, and sends the result on to the original device, to a
different device, or to the MOC. Others again keep what they are given -- a log
node records what reaches it, however many sources send to it, so that what
happened can be reconstructed later rather than only watched as it goes past.

Everything in that picture is a **node**, and what joins one node to another is
a **link**. Neither is written in the software. Both are read from a
configuration file at startup, which is the whole of the architecture: the
program is a set of node types and a machine for moving data along declared
links, and what a particular vehicle does is a file.

**A fault domain of its own.** TCSpecial runs as an ordinary process, so the
kernel keeps its work apart from everything else aboard: its memory is its
own, a fault in it ends it and nothing else, and a fault elsewhere cannot
reach into it. Each gateway -- to the MOC, to an F´ flight computer, to cFS's
software bus -- speaks UDP, so TCSpecial need not even share a processor with
the flight software it answers to. It can run on one of its own, beside the
devices it serves, and a failure on either side is held there. And the
domain can be divided further: a vehicle may run several tcspecials, each
with its own group of devices, so that one that fails leaves the rest
running, as `More than one tcspecial on a vehicle`_ describes.

**tcs-xtce and tcslog stand alone.** Two of the projects TCSpecial is built
from are products in their own right, meant to be used either with TCSpecial
or as independent tools by software that has nothing else of TCS: `tcs-xtce
<https://github.com/vomlehn/tcs-xtce>`__, the XTCE packet compiler and the
runtime the code it writes runs on, and `tcslog
<https://github.com/vomlehn/tcslog>`__, the TCS Onboard Log. Neither depends
on TCSpecial. Each has its repository, manual and packages, and its own
``make install-tools`` to set up what building it needs, so either can be
taken up without this one.

**C/C++, Rust and Python are all supported.** A program that runs aboard -- the
program of an app node, or a device that is a program rather than hardware --
is talked to through file descriptors it inherits, which a program in any of the
three already knows how to read and write, so it may be written in C, C++, Rust
or Python. On the ground, a station is built on ``tcsmoc`` in Rust, on
``tcsmoc-c`` in C or C++ -- the same library behind one header,
``tcsmoc-c/include/tcsmoc-c.h`` -- or on its Python spelling under
``python/``. Every interface offered to C is offered to C++ as well: a C header
can be included from C++ as it stands, and nothing in it is C that C++ will not
compile.

**cFS and F´.** Work is under way on using TCSpecial, its telemetry log tcslog
and its packet compiler tcs-xtce with the two flight software frameworks most
missions are built on, NASA's core Flight System and JPL's F´. What each
project brings to them, what has to change to fit, and in what order, is in
``third-party.rst``, beside this manual.

.. note::
   Integration with cFS and F´ is a work in progress. A vehicle can answer to
   either -- see `The fprime example`_, `The F´ bridge`_ and `The cfs
   example`_ -- and the rest of what ``third-party.rst`` describes is not
   built yet; nothing else in this manual depends on it.

What that buys
--------------

The reasons are given in the order TCSpecial ranks them. Where two designs
compete, the earlier item wins, and this list is what an argument about them
should cite.

**Reliability.** The whole of what a vehicle will do is one artifact, and it is
checked before any of it runs. Every link must name nodes that exist; a node
that computes a mean must have its inputs bound, all of them; a set of discrete
lines driven as outputs may not also be read as inputs. ``tcs-verify`` performs
those checks on the ground, against the same code that will perform them again
aboard, so a configuration that does not make sense is refused on a desk rather
than discovered in flight. What did fly is not a matter of memory either: the
beacon carries a digest of the configuration the spacecraft read, so the ground
can say which file is running. And a node can be reached only along a link
somebody declared -- there is no ambient path by which data arrives somewhere
nobody intended.

**Ease of use.** One file says what the system does, and it says it in the
words of the person who built the vehicle: a bus and an address, a chip and
three line numbers, an interval, a setpoint. Reading the file tells you what is
connected to what, which is the question actually asked of a telemetry system
at three in the morning. There is no code to read to find out where a sensor's
readings go.

**Maintainability.** A node knows nothing about its neighbours. It is handed
bytes and it produces bytes, and the links are somebody else's business, so a
type of interface is one module with one job and a test of its own. Adding a
type does not touch the machinery that moves data, and changing what a vehicle
does does not touch either.

**Flexibility and extensibility.** A new interface is a new node type; a new
computation is a new function or a program of its own. Neither disturbs the
graph. Rearranging a vehicle -- another sensor, a second heater circuit, the
same readings sent somewhere new -- is an edit to a configuration file, not a
build.

The vocabulary
--------------

These words are used precisely throughout, and some of them replaced older ones
that were used loosely.

node
    Anything the configuration can name and a link can join: a device, a
    gateway, or a compute element. The generic term.

device
    A node that is real hardware, reached over one of the interfaces. These
    were called *payloads*, which said what they were for rather than what they
    are, and said nothing at all about a device being driven rather than read.

device file
    A node reached as an entry in the filesystem -- ``/dev/urandom``, a named
    pipe, a file a program writes. The word *device* was used for this as well
    as for hardware, which made "device" ambiguous in exactly the places it had
    to be exact.

MOC
    The mission operations center, on the ground. Earlier text calls this the
    OC.

gateway
    The node the vehicle reaches what it answers to through -- the ground,
    over the radio, as a ``gateway_radio`` node, a Yamcs ground station, as a
    ``gateway_yamcs``, an F´ flight computer, as a ``gateway_fprime``, or a cFS
    flight computer's software bus, as a ``gateway_cfs`` -- written in the
    ``gateways`` section: a link carrying
    telemetry down and commands up. It was called ``moc`` while the
    ground was the only thing at the other end, and a configuration that still
    says ``moc``, ``moc-in``, ``moc-out``, ``tee-moc``, ``null-moc``,
    ``app_moc_veh`` or ``app-moc-arg`` is refused, naming the line and the
    word to write instead.

compute element
    A node that transforms what it is given. It may keep state between
    arrivals, which is what makes a control loop possible: an average over
    time, a comparison against a setpoint, a filter that remembers.

value
    A number on a link, in a unit: four bytes of a signed count of the
    unit's steps, most significant byte first -- micro-kelvin for a
    temperature, micro-volts for a voltage, millimetres for a length. A
    reading is a value in one unit from the conversion that made it to the
    computation, the log and the ground, so that comparing two readings is a
    comparison and not a conversion. The unit is not on the link: the
    configuration says it, a conversion stating it and a vote taking its
    inputs'. A step is finer than any part here resolves, so the number is
    exact rather than rounded in practice, and each unit reaches what its
    step allows -- 2147.483647 K either way for a temperature, 2147 km for an
    altitude -- with a number outside that refused where the value is made,
    naming the number. Where a value becomes text -- the lines a program reads and
    writes, or the value typed into a command -- it is converted at that
    boundary and nowhere else.

decision
    What a thermostat sends a device: 1 to assert and 0 to unassert, as the
    type its ``type-out`` names -- a ``boolean``, one byte, or the whole
    number a set of GPIO lines takes. It is not a value, and it is asserted
    on every sample rather than only when it changes.

group
    Devices that share one sampling interval, so that a set of sensors is read
    as close to simultaneously as the hardware allows rather than each on a
    clock of its own.

log node
    A node that records what reaches it rather than passing it on, built on the
    same ``tcslog`` the telemetry log uses. Any number of sources may link into
    one, so a flight's housekeeping is one log with the records interleaved as
    they happened. Its directory and its record format are configured, and
    every source must produce records that format can hold -- which is settled
    when the configuration is loaded, so a log never has to refuse a record in
    flight. Its segment files are named ``log-<name>-`` and a number, and
    tcslog takes at most 16 characters before the number, so a log node's name
    is at most 11 characters: tcs-verify, tcs-cfge and tcspecial refuse a
    longer one as an error, naming the line, and the fix is a shorter name,
    such as ``hkeeping`` for ``housekeeping``.

link
    A directed connection from one node to one or more destinations. A link
    with several destinations is how one reading reaches both the ground and an
    on-board computation; it is the "T" such an arrangement is usually drawn
    as. It is written as an attribute of the node it leaves rather than in a
    section of its own, so a node and what leaves it are read and written
    together, and noted on the node it arrives at as well, so that a node's
    entry says it is connected both ways.

terminal
    Where a link is attached: a node's **data source** is where data leaves it
    and a **data sink** is where data arrives. A terminal has a name, and the
    name says whose data it is and whether it arrives or leaves, not what is
    at the other end of it: ``world-`` is the device's own data on its way
    to the ground, ``moc-`` is what the ground sends on its way to a
    device, and ``-in`` arrives where ``-out`` leaves. So every ``-out`` is a
    data source and every ``-in`` a data sink. There are four of them, two per
    stream:

    .. figure:: vehicle-terminals.svg
       :width: 80%
       :alt: A node with world-in at the upper left and world-out at the
             upper right, readings flowing left to right towards the
             ground, and moc-in at the lower right and moc-out at the lower
             left, commands flowing right to left towards a device.

       A node's four terminals: the device's data along the top, towards
       the ground, and what the ground sends along the bottom, towards the
       devices.

    ``world-out`` is where a device's readings leave and ``world-in`` is
    where they arrive; ``moc-out`` is where what the ground sends leaves and
    ``moc-in`` is where it arrives. A device has ``moc-in`` and
    ``world-out``; a gateway link has ``world-in`` and ``moc-out``; a
    ``null-gateway`` has ``moc-in`` alone and a ``null-device``
    ``world-in`` alone; a ``tee-gateway`` has ``moc-in``, ``moc-out``
    and ``world-out``, and a ``tee-device`` ``world-in``, ``world-out``
    and ``moc-out``; an ``app_all_veh`` has all four; and a ``ping`` node
    has a device's pair, ``moc-in`` and ``world-out``. With no vehicle
    node in the way, a device's ``world-out`` connects to a gateway link's
    ``world-in``.

    A link is written as an attribute of the node it leaves, named after the
    data source it leaves by, one line each: the node the line reaches and the
    name it arrives there by, separated by a dot.

    .. code-block:: yaml

       - type compute:
           - compute: k_fore
             world-out:
               - gateway.k_fore
               - mean_temp.in0

    A link leaving a type with two data sources -- a tee, an ``app_all_veh``
    -- is written under the one it leaves by, which says which. One line needs
    no list: ``world-out: gateway.k_fore``.

    A data sink takes one data source; a data source may reach several sinks;
    and a gateway link's sink takes as many as the configuration gives it, every
    device's telemetry arriving at the ground on its own socket.

    The node at the arriving end lists, under each data sink, the names a
    line may arrive there by -- ``world-in: [k_fore]`` on the gateway, and a
    vote's world-in is its inputs, ``world-in: [in0, in1, in2]``. A line to a
    name its far end does not list is refused where the file is read, saying
    which names it does list. A name is one word with no dot in it, and may be
    listed with nothing arriving at it yet. tcs-cfge names a line it draws after
    the node it leaves, and adds the name to the list for you.

    Each terminal may be linked to one other: a ``world-out`` to a
    ``world-in``, a ``world-in`` to a ``world-out``, a ``moc-out`` to
    a ``moc-in``, a ``moc-in`` to a ``moc-out``. Anything else would
    carry one stream into the other. In tcs-cfge the terminals are drawn as
    small boxes in a node's corners, each with an arrow saying which way its data
    goes: the device's own data along the top pointing right, towards the
    ground, and what the ground sends along the bottom pointing left, towards
    the devices -- the canvas having the devices on the left, the vehicle in
    the middle and the gateway on the right. A link is made in three clicks:
    one of them, which takes a line in hand; the node the line is to reach,
    anywhere on it; and, in the menu that node shows, the input the line is to
    arrive at. Inputs that cannot take the line are in the menu greyed, saying
    why -- ``(fed by to_k1)``, ``(joined already)``. Escape, a right click or a
    click on bare sheet puts the line down. A line already drawn is picked up
    by clicking the terminal at either end of it: the next node clicked offers
    to move that end there, and the node it was picked up from, or the Delete
    key, offers to take it out. A click of either button on a line selects
    it, and the Delete key then takes it out; a right click also opens its
    menu, whose Delete does the same. A node or a physical component is
    selected by a click the same way, and a right click on a node opens its
    menu, Edit and Delete; Delete asks before the node goes. A click anywhere
    else on the sheet selects nothing. A subdiagram's box offers the nodes its file
    exports at that terminal; inside the subdiagram, its page has an edge in
    a margin either side, labelled *outside*, the left one left of the
    Physical pane, and clicking an edge terminal
    and then a node, or a node's terminal and then the edge, offers to show
    that node outside there or to hide it, and a new line to each node
    outside that can take it -- which shows the node outside as well. A
    subdiagram is opened by **Open** in its box's menu, in a window like the
    main one, with the same panes, lists, Physical pane and edits.
    A node with no terminal of that stream offers nothing, and a gateway link has none on its right at all: the device data it receives arrives at the
    ``world-in`` in its upper left, and what it sends leaves by the
    ``moc-out`` in its lower left.

    A terminal with nothing linked to it is a warning, from tcs-verify and
    from tcs-cfge, unless the node marks it as meant to be left unused. The
    mark is an attribute named for the terminal: ``moc-in-optional: true``,
    or ``<moc-in-optional>true</moc-in-optional>`` in XML, and likewise
    ``world-in-optional``, ``world-out-optional`` and ``moc-out-optional``.
    A sensor that is only read marks its ``moc-in``, a heater that is only
    driven marks its ``world-out``, and a gateway node that sends nothing
    marks its ``moc-out``. A command binding counts as a link from the
    gateway node it arrives on, at its ``moc-out``, and to the node it sets,
    at its ``moc-in``; a device reporting over the ``tcspecial`` section's
    ``device_telemetry`` counts as linked at its ``world-out``. A mark naming
    a terminal the node does not have, or saying anything but ``true`` or
    ``false``, is refused. A log, and a computation other than a rectangular
    wave, take no marks: what must be linked to them is their own rules'
    business, a vote's inputs for one. A rectangular wave's ``moc-out`` is
    always optional, and takes no mark either. A node with no link at all is
    warned about once, as a whole, rather than once for each terminal.
    tcspecial runs a configuration with unlinked terminals as it is: the
    warning is for a line somebody meant to draw, and the mark says that
    nobody did.

    A line's names are not written beside it in tcs-cfge. Resting the pointer
    on a line shows a tip: the node it leaves, the node it reaches and the
    input there where it names one, and under them whatever comment the
    file has for it. A physical line's tip names the component's terminal,
    which tells a line into a thermal mass's ``heat`` from one into its
    ``heater_1``, both entering the one box. The **View** menu zooms the
    sheet: **Zoom to the drawing** fits every node and component in the
    window, **Zoom to the selection** fits the node, line or component
    selected, **Actual size** draws it at its own size, and **Fit the
    width**, which is how a window starts, draws it as wide as the window
    and no wider than its own size.

``null-gateway`` and ``null-device`` nodes
    Vehicle nodes that take one stream and drop it: a ``null-gateway`` takes
    what the ground sends at its ``moc-in``, and a ``null-device`` takes a
    device's data at its ``world-in``. Neither has a data source, so nothing
    can be linked out of one. For a stream that has to go somewhere and has
    nowhere to go yet. They take no attributes.

``tee-gateway`` and ``tee-device`` nodes
    Vehicle nodes that take one stream and send each datum on both ways. A
    ``tee-gateway`` takes what the ground sends at its ``moc-in`` and sends
    it on by its ``moc-out``, as it was going, and again by its
    ``world-out``, as device data. A ``tee-device`` takes a device's data
    at its ``world-in`` and sends it on by its ``world-out`` and again by
    its ``moc-out``, as gateway data. A link cannot carry one stream into
    the other, so a tee is how what the ground sends reaches a ``world-in`` --
    the ground's own, to see what it sent, or a log's -- and how a device's
    reading reaches a ``moc-in``. Each data source may reach as many sinks
    as any other, so every link out of a tee gets a copy. A link out of one
    names the source it leaves by, there being two:

    .. code-block:: yaml

       - type tee-gateway:
           - compute: echo
             moc-out: [heater]
             world-out: [gateway]

    They take no attributes.

``cobs`` and ``length-framed`` nodes
    Vehicle nodes that stand between a device that frames what it sends and
    everything that reads it: each takes the device's frames at its
    ``world-in`` and sends what they held on by its ``world-out``, and
    frames what arrives at its ``moc-in`` for the device, by its
    ``moc-out``. See `Framing Nodes`_.

``ping`` node
    A vehicle node that answers the ground. Link a gateway link's
    ``moc-out`` to it and its ``world-out`` back to the gateway link. Each
    ping the ground sends, ``ping #<count> <time>``, comes back with a space and
    the vehicle's time on the end. Each time is seconds since the UNIX epoch
    with nine digits after the point, such as ``1760900000.000000001``, and the
    count starts at one. A message that is not a ping is refused and logged
    aboard, not answered. A ping node takes no attributes, and it cannot be
    stopped or started from the ground: both commands are answered
    ``InvalidCommand``.

command binding
    A statement that a named command from the MOC sets a named attribute of a
    node. It is how a setpoint reaches a control loop in flight.

XTCS, YTCS
    A configuration written in XML (``.xtcs``) and the same written in YAML
    (``.ytcs``), each held to a schema of its own, as XTCE is XML held to
    one: see `Configuration File Formats`_.

.. note::
   **What runs today.** The architecture above is what TCSpecial is being built
   into, and this manual describes it as the thing to configure against. What is
   in flight-ready shape at the time of writing is narrower: a node may be a
   device or a gateway link, and the links the software builds are the pair that
   joins one device to one gateway link in each direction. Compute elements,
   links with several destinations, groups with a shared interval, discrete
   lines driven as outputs are specified in ``tcspecial-design.rst`` and are
   being implemented in that order. Command bindings run: the ground sets a
   bound attribute of a node with a ``SET_NODE``. Where this manual describes
   something not yet running it says so in a note like this one, and the rule
   this project has always followed applies: the description stands, and a note
   records what is so today.

Assumptions
===========

Order of delivery
   A packet sent between the vehicle and the ground may be dropped, but
   the radio link delivers those that arrive in the order they were sent,
   and TCSpecial relies on it to. Nothing puts packets back in order.

Reliable datagrams
   Communication between components on the vehicle, and between
   components within the MOC, uses reliable datagrams: nothing there is
   lost, repeated or delivered out of order. Only the radio loses or
   repeats a packet.

Every configuration can be retrieved
   The MOC can retrieve every configuration the vehicle has ever run, by
   the SHA-256 checksum that names it. The checksum a beacon carries
   identifies the configuration tcspecial is running, and a ground station
   reads the vehicle's data and commands it with that configuration, so a
   station that hears a checksum it does not have at hand fetches the
   configuration it names rather than reading with another.

Guarding the assumptions
   Should either assumption about delivery fail in flight, the receiving end
   still drops anything older than what it has already taken: a command older
   than one tcspecial has already taken is answered ``Stale`` and not acted on,
   and a beacon older than one the ground has already heard counts for nothing.
   `What is assumed
   <https://vomlehn.github.io/tcspecial/docs/tcspecial-design.html#what-is-assumed>`__,
   in the design, says what else tcspecial and the ground rest on.

Limitations
===========

Platform
   TCSpecial runs only on Linux. Seven of its interface types use Linux's own
   kernel interfaces, and much of the rest needs POSIX processes, ``poll`` and
   Unix file descriptors. `Platforms and Porting
   <https://vomlehn.github.io/tcspecial/docs/tcspecial-design.html#platforms-and-porting>`__,
   in the design, says which parts are Linux-only and how they might be carried
   to a real-time operating system.

Floating point
   A flight processor with floating-point hardware is strongly suggested.
   TCSpecial uses floating point aboard, in the compute nodes -- ``vote``,
   ``thermostat``, ``to_value`` and ``process`` among them -- and in
   reading numbers, units and intervals from a configuration. Without the
   hardware the compiler does the arithmetic in software, which is much
   slower, so a configuration that keeps up on a desk may not keep up in
   flight.

Number of nodes
   A node's id is its position among the names of all the configuration's nodes
   -- the gateways, vehicle and devices sections, in the top file and in the
   files it includes, sorted by name -- counting from nought, and it is 32 bits.
   A node's telemetry port is a base plus its id, so a base of *B* leaves room
   for ids up to 65535 - *B*, counting every node, not only devices. A
   configuration whose ports would pass 65535, or that puts two sources on the
   same address and port, is refused when the file is read.

Times
   Times are 64-bit counts of microseconds since the UNIX epoch, which run
   to the year 586524; all ones means the clock failed. The beacon interval,
   ``beacon.default_interval``, and the interval until the MOC connects,
   ``beacon.reset_interval``, are at most 2\ :sup:`64` - 1 microseconds,
   about 585,000 years, the longest tcspecial can time; the reset interval
   is no longer than the beacon interval.

Command sequence numbers
   A ground client numbers its commands from 1 in 32 bits. After
   4294967295 commands the number wraps to 0 and starts again, so a client
   that sends more than that reuses numbers.

Counters
   The beacon's sequence number is 32 bits and wraps, and the ground takes
   a sequence that goes backwards as a restart: at one beacon every 5
   seconds, that happens after about 680 years. Nothing else counts
   starts: there is no generation number.

Data sizes
   Aboard, one read delivers at most 4096 bytes, so ``max_length`` is at
   most 4096.

Installing
==========

Everything installs under one prefix, ``/opt/tcs``, which the filesystem
hierarchy standard gives an add-on package of its own, with its host
configuration in ``/etc/opt/tcs`` and its variable data in ``/var/opt/tcs``.
tcslog, tcslog-tools and tcs-xtce install under the same prefix, so a
machine with all of them has one ``bin``, one ``lib`` and one ``include`` to
be told of.

Which way to take depends on what you are doing:

* **Trying TCSpecial, writing configurations, or running a ground
  station** takes the packages: see `From the packages`_. `Getting
  started <getting-started.html>`__ does the same and then runs the
  examples.
* **A Rust program** -- a ground station, or a tool -- names the crates it
  is built on in its ``Cargo.toml``: see `On crates.io`_.
* **Working on TCSpecial itself**, or building it for a vehicle, takes a
  checkout: see `Building from the Source`_.

From the packages
-----------------

The packages are for x86-64 Linux with glibc 2.35 or later: Ubuntu 22.04
or later, Debian 12 or later, or a current Fedora. ``ldd --version`` says
which glibc you have; on an older system, see `Trying the packages in a
container`_.

1. Download the 0.4.0 packages from the `GitHub release
   <https://github.com/vomlehn/tcspecial/releases/tag/v0.4.0>`__. On
   Ubuntu or Debian:

   .. code-block:: console

      $ mkdir tcs-0.4.0 && cd tcs-0.4.0
      $ release=https://github.com/vomlehn/tcspecial/releases/download/v0.4.0
      $ for p in tcspecial tcsmoc tcs-tools tcspecial-test tcspecial-examples
      > do curl -fLO "$release/${p}_0.4.0-1_amd64.deb"; done

   On Fedora, ``${p}-0.4.0-1.x86_64.rpm`` in place of
   ``${p}_0.4.0-1_amd64.deb``. `The packages`_, below, says what each
   holds; leave out what you don't need. A vehicle needs only
   ``tcspecial``, and a ground station only ``tcsmoc``.

2. Install them, giving each file's path, ``./`` included, so that the
   installer takes the files rather than looking for packages of those
   names. It fetches what they depend on:

   .. code-block:: console

      $ sudo apt update && sudo apt install ./*.deb      # Ubuntu, Debian
      $ sudo dnf install ./*.rpm                         # Fedora

3. Log out and in again, so that your shell has ``/opt/tcs/bin`` on its
   path, or, in the shell you have:

   .. code-block:: console

      $ export PATH=/opt/tcs/bin:$PATH

4. Check it. ``tcsx`` lists the examples:

   .. code-block:: console

      $ tcsx
      battery
      beacon
      can (needs the kernel's dummy devices)
      ...
      thermostat

   and ``tcs-verify`` passes one, printing nothing, as it does for a
   configuration with no problems:

   .. code-block:: console

      $ tcs-verify /opt/tcs/share/examples/tcspecial/minimal/minimal.ytcs
      $ echo $?
      0

To remove them: ``sudo apt remove tcspecial tcsmoc tcs-tools
tcspecial-test tcspecial-examples``, or the same with ``sudo dnf
remove``. A vehicle's configuration and its state, in ``/etc/opt/tcs``
and ``/var/opt/tcs``, are the mission's, and are left.

The packages
------------

There are six, each built as a ``.deb`` and as an RPM, because a package
with operational code holds nothing else (see `The categories of TCS
software <manual.html#the-categories-of-tcs-software>`__):

``tcspecial``
   Operational code: what flies. ``bin/tcspecial``, with its README,
   licenses and notices in ``share/doc/tcspecial``; and empty
   ``/etc/opt/tcs/tcspecial`` and ``/var/opt/tcs/tcspecial`` for a
   vehicle's configuration and its state and telemetry. No ``segsend``: a vehicle that keeps a log puts its own
   in ``/opt/tcs/bin``, beside tcspecial (see `Where the logs' segments
   go`_).
``tcsmoc``
   Operational code: what a ground station is built on.
   ``lib/libtcsmoc-c.so.7`` and ``lib/libtcsmoc-c.a`` with
   ``include/tcsmoc-c.h`` and ``lib/pkgconfig/tcsmoc-c.pc``; the Python
   packages ``tcsprotocol`` and ``tcsmoc`` in ``lib/python3/site-packages``;
   and the XTCS, YTCS and simulator schemas in ``share/tcspecial/schema``.
   It was ``tcspecial-moc``, which it replaces.
``tcs-tools``
   Software tools, which never fly. ``bin/tcs-cfge`` with its descriptions in
   ``share/tcs-cfge``; ``bin/tcs-verify``; and the Python ``tcs_ui``, the
   ``tcs-ui`` distribution, with a ``.pth`` file of its own. It depends on
   ``tcsmoc``, since ``tcs_ui`` imports ``tcsmoc``.
``tcspecial-test``
   Verification tools, which never fly. ``bin/tcs-moc`` and ``bin/tcs-sim``;
   ``bin/segsend``, the test one, which deletes each segment it is given; and
   the five test app programs, in ``libexec`` because tcspecial runs them
   rather than a person -- a configuration names one as ``executable:
   /opt/tcs/libexec/app_dev``. It depends on ``tcspecial``,
   because an installed tcs-moc starts the tcspecial and the tcs-sim installed
   beside it. The test ``segsend`` is here rather than in ``tcspecial`` because
   a vehicle that flew it would throw its telemetry away, and because a package
   that owned ``/opt/tcs/bin/segsend`` would overwrite a mission's own on every
   upgrade.
``tcspecial-doc``
   The manuals and designs, as HTML with their figures and screenshots, in
   ``share/doc/tcspecial-doc/docs``. Documentation alone, for whoever
   writes or reads configurations: no vehicle or station needs it to run.
   The manuals' figures are the examples' diagrams, so it depends on
   ``tcspecial-examples``.
``tcspecial-examples``
   The examples, in ``share/examples/tcspecial``: each one's
   configurations, in both spellings with their XTCE, simulator files and
   diagrams, and the programs it runs, laid out as in ``examples/``; the
   examples' Rust ground stations, ``bin/beacon`` and
   ``bin/lorem_gateway``; and ``bin/tcsx``, which runs an example from
   them. ``tcsx`` lists the examples, and ``tcsx NAME`` runs one, as its
   ``make run-`` target does in a checkout; ``--no-memlock`` runs it on a
   desk that cannot lock tcspecial's memory. It depends on
   ``tcspecial-test``, ``tcs-tools`` and ``tcsmoc``, whose programs and
   Python the examples run.

Each takes the place of what was in an earlier package, so an upgrade
from 0.1.0, when there were three -- ``tcspecial``, ``tcspecial-moc`` and
``tcspecial-test`` -- moves each file to its new package.

A package also installs what makes ``/opt/tcs`` usable without being told
of it, each file named after the package so that no two own one:
``/etc/profile.d/<package>.sh``, which puts ``/opt/tcs/bin`` on ``PATH`` --
or, for ``tcsmoc``, which has no programs, ``/opt/tcs/lib/pkgconfig`` on
``PKG_CONFIG_PATH``; ``/etc/ld.so.conf.d/tcsmoc.conf``, which puts
``/opt/tcs/lib`` on the loader's path; a ``tcsmoc.pth`` in the system
python3's own directory -- ``/usr/lib/python3/dist-packages`` on Debian,
``/usr/lib/python3.<minor>/site-packages`` on Fedora, which has no
directory every python3 reads, where the RPM writes it for the python3
installed -- which puts the Python on python3's path;
and ``/usr/lib/systemd/system/tcspecial.service`` (see `Running tcspecial
under a supervisor`_).

Trying the packages in a container
----------------------------------

``container/`` keeps a test system in a container, Kubuntu's for the
``.deb`` files and Fedora's for the RPMs, in which the packages are
installed and tried as an administrator would, without touching the
machine it runs on. ``container/bin/start`` starts it and opens a
terminal window with a shell in it; closing the window stops it, keeping
what was done in it. The first time, or with ``--rebuild``, it is made
from scratch, with the newest packages built here and in the TCS
checkouts beside this one installed in it. It uses Podman, and ``make
container`` in ``container/`` builds both images. See `The TCS test
container <../container/index.html>`__.

.. code-block:: console

   $ make packages
   $ container/bin/start             # the .debs, in Kubuntu
   $ container/bin/start --fedora    # the RPMs, in Fedora
   $ container/bin/start --rebuild   # Kubuntu, made again from scratch

Three commands in the container use what is installed. The window's
shell says how to use them as it starts, and each lists the examples it
knows: ``tcsx`` given no name, ``cfge`` and ``xtcee`` given ``-e`` with
none.

``tcsx [NAME]``
    Runs one of tcspecial's examples, or with no name lists them.

``cfge FILE``, ``cfge -e NAME``
    Edits a configuration in tcs-cfge: FILE, which need not exist yet, or
    the ``.xtcs`` file of the example NAME, with its simulator file. The
    examples are copied to ``~/tcspecial-examples`` the first time, and
    edited there.

``xtcee FILE``, ``xtcee -e NAME``
    Edits XTCE in tcs-xtcee: FILE, or the ``.xtce`` file of the example
    NAME, one of tcs-xtce's examples of XTCE or one of tcspecial's, each of
    which has the XTCE of the vehicle it configures; every document of an
    example made of several is opened together, as one mission.

.. code-block:: console

   $ tcsx thermostat
   $ cfge -e thermostat
   $ xtcee -e housekeeping

Programs everywhere, not only in a login shell
----------------------------------------------

The packages' ``/etc/profile.d`` scripts put ``/opt/tcs/bin`` on ``PATH``,
but only a login shell reads them: ``sudo``, ``cron``, a systemd unit and
other minimal environments do not see it, and find the programs only by
their full path. So each package with programs ships
``/opt/tcs/sbin/<package>-links``,
which links that package's programs into ``/usr/local/bin`` -- on every
path, ``sudo``'s ``secure_path`` included, and the administrator's own,
which is where the filesystem hierarchy standard lets an administrator link
an ``/opt`` package's programs. Installing a package never does it; it is
the administrator's choice:

.. code-block:: console

   # /opt/tcs/sbin/tcspecial-links
   # /opt/tcs/sbin/tcs-tools-links
   # /opt/tcs/sbin/tcspecial-test-links
   # /opt/tcs/sbin/tcspecial-links --dir /opt/bin

Each links only its own package's programs, named in it when it was
installed, never everything in ``/opt/tcs/bin``, which every TCS package
shares. A name already taken in the directory -- a file, or a link to
somewhere else -- is left alone and said, and the script exits 1 once it has
linked the rest. A directory that is not there is not made. To undo it:

.. code-block:: console

   # /opt/tcs/sbin/tcspecial-links --remove

which takes away only links to the package's own programs. Removing a
package does this itself, in ``/usr/local/bin`` and ``/opt/bin``, so no
link is left pointing at nothing. After a ``make install-files``, ``make
links`` and ``make unlinks`` run every package's script, with ``LINKDIR`` for
another directory.

Checking the installation
-------------------------

Each package with programs -- ``tcspecial``, ``tcs-tools``,
``tcspecial-test`` and ``tcspecial-examples`` -- installs a check of
them, which anyone can run once it is installed, with no ``sudo``,
network or display:

.. code-block:: console

   $ /opt/tcs/libexec/check/tcspecial
   $ /opt/tcs/libexec/check/tcs-tools
   $ /opt/tcs/libexec/check/tcspecial-test
   $ /opt/tcs/libexec/check/tcspecial-examples

Each takes a few seconds, in a temporary directory it removes. The checks
read the ``minimal`` example's configuration, which the check carries:
``tcspecial`` lists its device types and ``tcsload`` verifies the
configuration; ``tcs-cfge`` prints it to a PDF, ``tcs-verify`` verifies
it and gives the interface digest it states, and ``tcs-conflict`` finds
the sockets two runs of it would share; the test ``segsend`` deletes a
segment it is given. The programs that start others, open windows or
bind sockets -- ``tcs-moc``, ``tcs-sim``, ``tcs-relay`` and the
examples' ground stations -- are only run far enough to read their
command lines, and ``tcsx`` lists the examples installed. The kernel's
dummy devices, which need root, are not made.

Each check prints a line, ``ok: <program> <what>`` or ``FAIL: <program>
<what>: <why>`` followed by the program's last lines of output; a
summary ends it. It exits 0 if every check passed, 1 if any failed, and
2 if a program is missing. A failure usually means a library a program
needs is missing or the package was damaged: install the package again
with ``apt`` or ``dnf``, which brings what it needs.

The Python alone
----------------

``python/pyproject.toml`` makes ``tcsprotocol`` and ``tcsmoc``, the
operational code, one distribution, ``tcspecial-moc``, and
``tcs-ui/python/pyproject.toml`` makes ``tcs_ui``, a software tool, one of
its own, ``tcs-ui``, which needs the first:

.. code-block:: console

   $ pip install ./python
   $ pip install ./tcs-ui/python

The first brings PyYAML, which reads a YAML configuration and the link
table every station reads its ports and APIDs from, through libtcsmoc-c,
which is installed with the ``tcsmoc`` package or built with ``cargo build
-p tcsmoc-c``. ``tcs_ui`` needs tkinter, which pip cannot install: ``python3-tk`` on
Debian, ``python3-tkinter`` on Fedora. The XTCE documents the interface
digest is taken over, and the part of tcs-xtce that takes it, are inside
``tcsprotocol``, so an installed station needs nothing from the source tree.

A C or C++ ground station
-------------------------

With ``/opt/tcs/lib/pkgconfig`` on ``PKG_CONFIG_PATH`` -- the ground
package's profile script puts it there -- a station includes
``<tcsmoc-c.h>`` and is built with what ``tcsmoc-c.pc`` says:

.. code-block:: console

   $ cc  station.c   $(pkg-config --cflags --libs tcsmoc-c)
   $ c++ station.cpp $(pkg-config --cflags --libs tcsmoc-c)

That links with ``libtcsmoc-c.so.7``, which the loader finds through the
ground package's ``ld.so.conf.d`` file. The ``4`` is libtcsmoc-c's ABI
version, which is not the package's: it goes up only when a station built
against the old ``tcsmoc-c.h`` would not work with the new library, so an
upgrade that keeps it needs no station rebuilt. See tcsmoc-c's README. A
station linked with ``libtcsmoc-c.a`` instead names it and what it needs
besides:

.. code-block:: console

   $ cc station.c $(pkg-config --cflags tcsmoc-c) \
       /opt/tcs/lib/libtcsmoc-c.a \
       $(pkg-config --static --libs-only-l tcsmoc-c | \
         sed 's/-ltcsmoc-c//')

On GitHub
---------

The source, its history, its issues and its releases are at
https://github.com/vomlehn/tcspecial. A release carries the packages
`Installing`_ describes, as ``.deb`` and RPM files, beside the source; the
manuals and design documents, this one among them, are read on the web at
https://vomlehn.github.io/tcspecial/. TCSpecial is built with two projects
of its own beside it, each on GitHub too: `tcslog
<https://github.com/vomlehn/tcslog>`__, the onboard log, and `tcs-xtce
<https://github.com/vomlehn/tcs-xtce>`__, the packet compiler.

On crates.io
------------

The operational crates are published on `crates.io <https://crates.io>`__,
the Rust package registry, under their own names, so a program built on one
names it in its ``Cargo.toml`` as it would any crate and Cargo fetches it
from there, and its documentation is on `docs.rs <https://docs.rs>`__ under
the same name:

.. list-table:: The crates on crates.io
   :header-rows: 1
   :widths: 25 75

   * - Crate
     - What it is
   * - `tcspecial <https://crates.io/crates/tcspecial>`__
     - The flight software.
   * - `tcsprotocol <https://crates.io/crates/tcsprotocol>`__
     - What the ground and the vehicle share: the command and telemetry
       protocol, and how every configuration file is read and checked.
   * - `tcsmoc <https://crates.io/crates/tcsmoc>`__
     - What a ground station is built on: commands, the vehicle's data and
       its beacons.
   * - `tcsapp <https://crates.io/crates/tcsapp>`__
     - The file interfaces an app node's program is run with.
   * - `tcsverify <https://crates.io/crates/tcsverify>`__
     - The checking of a configuration and its simulator file, which every
       TCS program checks through.
   * - `tcsos <https://crates.io/crates/tcsos>`__
     - What the TCS programs ask of the operating system.
   * - `tcs-diagram <https://crates.io/crates/tcs-diagram>`__
     - How a configuration is drawn, which tcspecial's visual window draws
       with. It is not operational code and never flies; it is published
       because the visual window may be used in ground testing on real
       devices, not simulated ones.

tcsmoc-c and tcsmoc-python, tcsmoc's bridges to C and C++ and to Python,
are not on crates.io: they reach users in the ``tcsmoc`` package and the
``tcspecial-moc`` distribution. Nor are the tools -- tcs-cfge, tcs-verify,
tcs-conflict, tcs-ui, tcs-moc and tcs-sim -- which come in the packages
`Installing`_ describes, or are built from this repository.

The crates TCSpecial is built from, its own projects' among them --
`tcslog <https://crates.io/crates/tcslog>`__ and `tcsxtce
<https://crates.io/crates/tcsxtce>`__ -- are fetched from crates.io too
(see `Crates Used`_).

On PyPI
-------

The Python a ground station is built on -- the ``tcsprotocol`` and
``tcsmoc`` packages, one distribution, ``tcspecial-moc`` -- and ``tcs_ui``,
the ``tcs-ui`` distribution, are to be published on `PyPI
<https://pypi.org>`__, the Python package index, under those names. They
are not there yet. Until they are, they are installed from the source, as
`Installing`_ says, or with the ``tcsmoc`` and ``tcs-tools`` packages.

Getting Started
===============

`Getting started <getting-started.html>`__, a guide of its own, takes
you from the packages to a vehicle, a simulator of its hardware and a
ground station running on your desk, in about fifteen minutes. In short,
with the packages installed:

.. code-block:: console

   $ tcsx --no-memlock thermostat

starts tcs-moc, the test ground station, which starts tcs-sim, the device
simulator, and tcspecial on the thermostat's configuration. Press
``Connect`` in tcs-moc's window, and the readings come down. Closing
tcs-moc's window stops all three. `The thermostat example`_ says what it
does.

Then:

* `Building a vehicle <building-a-vehicle.html>`__ builds a small lunar
  lander's science deck in ten stages, each a configuration that runs on
  your desk, and is the way to learn to write a configuration.
* `The Examples`_ describes every example ``tcsx`` runs.
* If something doesn't go as described, see `Troubleshooting`_.

Running the Programs
====================
The Makefile names a configuration once and gives it to every program that needs
it, which is the point: tcs-moc builds its panels from the tcspecial
configuration and hands that same file to the tcspecial and tcs-sim it starts,
so a program
reading a different one would serve or simulate devices the panels do not
describe.

``TCSPECIAL_CONFIG_FILE`` is the configuration, named without a suffix:
``$(TCSPECIAL_CONFIG_FILE).ytcs`` is the tcspecial configuration, which
reaches every program as a command line argument. It defaults to
``tests/manual/thermostat``. ``TCSPECIAL_SIM_FILE`` is the simulator
configuration, which reaches tcs-sim through the environment -- and tcs-moc
too, which it inherits the same way: tcs-moc acts on none of it, and reads it
only so a panel can show what the tcs-sim it started is simulating. It
defaults to the file beside the configuration, ``$(TCSPECIAL_CONFIG_FILE)-sim.yaml``,
as the examples and the thermostat fixture name theirs.

The fixture lives under ``tests/manual`` because running it is something a
person does at a terminal: it opens sockets and device nodes, so it does not
belong in a test that runs on every build.

The two windows open at opposite edges of the display -- tcs-moc at the top and
tcs-sim at the bottom -- because they are read together and would otherwise
land on top of each other. It is a request to the window system: X11 honours
it, Wayland may ignore it, and a tiling window manager will do as it likes.

Everything at once
------------------
``make runmocy`` runs tcs-moc, which starts a tcspecial and a tcs-sim of its
own:

.. code-block:: console

   $ make runmocy
   $ make runmocy TCSPECIAL_CONFIG_FILE=examples/minimal/minimal
   $ make runmocy TCSPECIAL_CONFIG_FILE=examples/thermostat/thermostat

The last letter is the spelling of the tcspecial configuration it reads:
``runmocy`` the YAML and ``runmocx`` the XML. Both take the same
``TCSPECIAL_CONFIG_FILE``, and add the suffix themselves, so the two are one
configuration read two ways rather than two configurations. The simulator configuration is not
spelled by it: only tcs-sim reads that one, and tcs-moc merely passes it on.

Both files are named because tcs-moc passes the tcspecial configuration on to
its children and never reads the simulator configuration, which reaches tcs-sim
by being in tcs-moc's environment. Naming only one of a pair is how the two
files come to describe different sets, which is reported rather than run:
every data handler must have a simulated device naming it.

If a tcspecial is already running, tcs-moc attaches to it instead of starting a
second -- it asks by PING -- and leaves it running when the window is closed.
One it starts itself is started on the address it will send commands to, so
that half of the question never arises.
Starting a second never worked: the command interpreter's address can be bound
once. What it is serving, though, is the configuration it was started with: one
left over from an earlier configuration goes on serving that one's nodes,
and a device the new file plainly contains is then answered ``NotFound``.
Stopping it and letting tcs-moc start a fresh one is the fix; tcspecial's log
says which handlers it does serve.

Run out of the source tree, tcs-moc starts its tcspecial and tcs-sim with
``cargo run``, which builds each first, so a child is never older than the
source. An installed tcs-moc -- one with no cargo build directory beside it,
such as ``/opt/tcs/bin/tcs-moc`` -- starts the ``tcspecial`` and ``tcs-sim``
in its own directory instead, so a ground station needs neither cargo nor
the source to run one; see `Installing`_. Where either is not there it
starts neither, and says which program is missing, where it looked, and
which package puts it there: ``tcspecial`` for tcspecial, ``tcspecial-test``
for tcs-sim. It never looks for them anywhere else, as a program found on
``PATH`` could be another install's, at another version.

One program at a time
---------------------
Useful when a program is to be run under a debugger, or restarted without
disturbing the others, or watched with its own logging.

.. code-block:: console

   $ make run TCSPECIAL_CONFIG_FILE=tests/manual/thermostat
   $ make runsim TCSPECIAL_CONFIG_FILE=tests/manual/thermostat
   $ make runmocy TCSPECIAL_CONFIG_FILE=tests/manual/thermostat

``make run`` passes only the tcspecial configuration: tcspecial does not
simulate anything. ``make runsim`` passes both, because tcs-sim run on its own
needs the devices as well as the simulator configuration -- and one variable
names both, so they cannot be given for different sets. Started in that order,
tcs-moc finds the tcspecial already running and attaches to it.

``make runmocy`` runs tcs-moc on the YAML spelling of the set and
``make runmocx`` on the XML:

.. code-block:: console

   $ make runmocx TCSPECIAL_CONFIG_FILE=tests/manual/thermostat

One target per spelling rather than one target and a variable, so that a
spelling is asked for the way everything else here is asked for -- by name,
with nothing to remember about which variable selects it. The two are
otherwise the same target. A set is transcribed by hand into the other format,
so running the one you have not run lately is how the transcription gets
exercised; the simulator configuration is YAML in both cases, there being only
one of it, and ``make runverifyy`` and ``make runverifyx`` check the two
spellings the same way.

What the programs take without the Makefile
-------------------------------------------
.. code-block:: console

   $ cargo run --bin tcspecial -- tests/manual/thermostat.ytcs
   $ DEVICE_SIM_YAML=examples/thermostat/thermostat-sim.yaml \
       cargo run --bin tcs-sim -- tests/manual/thermostat.ytcs
   $ DEVICE_SIM_YAML=examples/thermostat/thermostat-sim.yaml \
       cargo run --bin tcs-moc -- tests/manual/thermostat.ytcs

Every tcspecial configuration above may end in ``.xtcs`` instead, and the same
commands then run the same set in the other format:

.. code-block:: console

   $ cargo run --bin tcspecial -- tests/manual/thermostat.xtcs
   $ DEVICE_SIM_YAML=examples/thermostat/thermostat-sim.yaml \
       cargo run --bin tcs-sim -- tests/manual/thermostat.xtcs
   $ DEVICE_SIM_YAML=examples/thermostat/thermostat-sim.yaml \
       cargo run --bin tcs-moc -- tests/manual/thermostat.xtcs

The extension is what says how to read a file -- see `Configuration File
Formats`_ -- and it is read rather than guessed at, so a name ending in
neither is refused rather than parsed as whichever the program tried first.
The simulator configuration is YAML in these examples because
``DEVICE_SIM_YAML`` names a file whose extension says the same thing: a
simulator configuration may be XML as well, and the variable's name is older
than that.

An argument naming the configuration file beats any environment variable
naming one.
Failing an argument, tcspecial reads ``DEVICE_CONFIG_PATH`` and tcs-sim reads
``SIM_DEVICE_CONFIG_PATH``; failing that, every program reads
``tests/manual/thermostat.ytcs``. Tcs-moc has no variable of its own,
because the programs it starts inherit its environment: a variable naming
tcs-moc's file would name theirs as well.

tcs-sim alone takes several configuration files, for two tcspecials on one
vehicle whose devices read one physical model: it simulates all of them in
one world, from one simulator file they share. That file is beside none of
them, so it is named, by ``--simulator=FILE`` or ``DEVICE_SIM_YAML``, and
each device it simulates belongs to exactly one of the
configurations. See the `tcs-sim manual <tcs-sim.html>`__.

.. code-block:: console

   $ cargo run --bin tcs-sim -- \
       --simulator=lander-sim.yaml lander-a.ytcs lander-b.ytcs

The configuration file is the only argument tcspecial takes. Where it serves
commands is in ``tcspecial.ytcs``:

.. code-block:: yaml

   tcs_cmd:
     recv: "0.0.0.0:4000"           # commands about the spacecraft
     send: "127.0.0.1:4100"         # the MOC's own end of that link
   device_command:
     source_base: "127.0.0.1:4300"  # a device's commands come from here
     dest_base: "0.0.0.0:4200"      # and are taken here, plus its own id

Two links, because what the ground needs in a hurry must never be queued
behind what it asked for at leisure: a restart waiting behind a device's
statistics is a spacecraft that cannot be rescued while it is busy. ``PING``,
``RESTART_ARM``, ``RESTART`` and ``CONFIGURE`` go to ``tcs_cmd.recv``;
``START_NODE``, ``STOP_NODE``, ``SET_NODE``, ``QUERY_NODE`` and
``QUERY_NODE_SAMPLE`` go to ``device_command.dest_base``, one socket for
every node, the node's id being in the command, and so does
``QUERY_THREADS``, which is about the vehicle's threads but asked at
leisure, ``QUERY_CONSOLIDATOR``, which asks what a consolidator has
sent, and ``QUERY_STATUS``, which asks what is wrong beside the nodes.
``CONNECT`` goes to ``tcs_cmd.recv`` with the rest of the spacecraft's own:
it asks whether there is a connection to the vehicle at all, and a ground
station without one has nothing to ask a device. One table in the library
says which is which, so the two ends cannot disagree about it.

Both are required, and they must differ -- one socket cannot be two links.
Nothing else may bind either of them: a device given port 4000 is refused
where its file is read, since it would take the commanding with it.

The two links are waited on together, so a node command that takes its time
holds up nothing on the other one. tcspecial says where both are as it starts,
as the sockets were bound:

.. code-block:: console

   commands: spacecraft on 0.0.0.0:4000, nodes on 0.0.0.0:4200

A command sent to the wrong one of the two is refused rather than served: it
means one end is not reading the configuration the other is, and that is the
last fault to hide on the link the spacecraft is restarted over.

A spacecraft command is also taken only from where the configuration says the
MOC sends them -- ``tcs_cmd.send``, which the MOC binds for that link -- and
anything else arriving there is ignored, with nothing sent back to the sender.
The other three links are checked the same way: the MOC takes a response only
from the socket its command went to, a beacon only from ``beacon.send``, and a
device's telemetry only from ``device_telemetry.source_base`` counted on by
that device's id. Where the configuration names every interface --
``0.0.0.0``, which the vehicle's side usually is -- the port is all there is to
compare against, the address a datagram carries then being whichever interface
it came in on.

Each ignored datagram says so on the console, naming where it came from and
where the configuration expected it from:

.. code-block:: console

   a command came from 127.0.0.1:53124 and not from 127.0.0.1:4100, which is where the configuration says the MOC sends from -- ignored

Which is the message to look for when a link is deaf: it tells a link nothing
is sending on from a link whose two ends have been given different files.

The MOC opens both when it connects, and says so:

.. code-block:: console

   Connected to 127.0.0.1:4000, device commands to 127.0.0.1:4001

The address box is the host and the spacecraft's command port, as before;
device commands go to the same host on the port ``tcspecial.ytcs`` states,
so moving the link moves both by typing one address. The MOC sends each
command on the link it belongs on, and asks ``CONNECT`` of the spacecraft's:
what comes back is what that end read, and ``Last Response`` says whether it
is what this MOC read.

Where its beacons come from, where they are received, and how often belong to
the configuration -- its ground station being what listens for its beacons -- and are
stated in the ``tcspecial`` section of the set's own device configuration
file:

.. code-block:: yaml

   tcspecial:
     beacon:
       default_interval: 5 s
       recv: "127.0.0.1:5650"
       reset_interval: 1 s
       send: "0.0.0.0:5550"

What the vehicle answers to
---------------------------

The section's ``gateway`` says what commands the vehicle and takes its
telemetry, and every configuration states it:

.. code-block:: yaml

   tcspecial:
     gateway: "radio"

``radio`` is the ground, over UDP through the vehicle's radio. ``yamcs`` is a
Yamcs ground station, over the same UDP links, every packet carrying a CCSDS
primary header: see below, and `The ping-yamcs example`_. ``fprime`` is an
F´ flight computer, through a bridge component in its deployment, over the
same links in the same protocol: see `The fprime example`_. ``cfs`` is a cFS
flight computer's software bus, which tcspecial joins as a peer of its SBN,
every link carried over that one peer as message IDs rather than sockets: see
`The cfs example`_, which says what such a section states. An attribute of
the other kind's links -- a ``tcs_cmd.recv`` in a configuration that answers
to cFS, an ``sbn`` in one that answers to the radio -- is refused by name,
saying what that kind states instead.
A configuration that says nothing is refused too, rather than given ``radio``:
what a vehicle answers to is a fact about the mission, and the kind decides
how every link below is written.

The gateway nodes are written in the ``gateways`` section: a radio's under
``- type gateway_radio:``, a Yamcs station's under ``- type gateway_yamcs:``,
an F´ bridge's under ``- type gateway_fprime:``, a cFS software bus's under
``- type gateway_cfs:``, each one ``- gateway:`` and its name. Every
node there is of the kind ``tcspecial.gateway`` names, and one of another kind is refused,
naming both, because a vehicle answers to one: commands, beacons and data all go
the one way.

Nothing in the configuration says how what crosses a gateway is framed: the
node type does. ``gateway_radio`` and ``gateway_fprime`` both carry
tcspecial's packets as they are, one to a datagram, the F´ bridge speaking
the radio's own protocol; ``gateway_cfs`` wraps each in the cFS packet the
cFS software bus carries, and strips it from each it takes, refusing and
counting as malformed what is not framed so.

``gateway_yamcs`` puts a six-octet CCSDS Space Packet primary header, with no
secondary header, on every packet the vehicle sends the ground, and takes one
off every packet it takes, refusing and counting what is not framed so --
with the wrong packet type, the wrong APID, a secondary header, a segment, or
a length field that is not the packet's. The ground's packets are
telecommands and the vehicle's telemetry, each unsegmented, each sender
counting its own sequence per APID. Each link states its APID:

.. code-block:: yaml

   tcspecial:
     gateway: "yamcs"
     beacon:
       apid: "0x100"       # the beacon
     device_telemetry:
       apid_base: "0x300"  # each untouched device's telemetry, plus its id
     tcs_cmd:
       apid: "0x101"       # commands, and their answers
   gateways:
     - type gateway_yamcs:
         - gateway: gateway
           apid_base: "0x200"

A gateway node's uplink takes telecommands of its ``apid_base``, and each
source sends through it as telemetry of ``apid_base`` plus its node id. A
device nothing in the drawing touches, which reports over
``device_telemetry``, is framed too: its telemetry goes as telemetry of
``device_telemetry.apid_base`` plus its node id, to ``dest_base`` plus the
same id. An APID is counted as a port is, so a ground station finds a
device's APID where it finds its port. ``beacon.apid``, ``tcs_cmd.apid`` and
``device_telemetry.apid_base`` are required in a yamcs configuration and
refused in any other, as ``apid_base`` is on any node but a ``gateway_yamcs``.
Each APID, counted ones included, is 0 to ``0x7FF``, and no two links may
share one: the beacon, the commands, each gateway node's uplink and each of
its sources, and each untouched device. The one exception is a gateway
node's uplink and the downlink of the node of node id 0 through it, one
telecommands and the other telemetry. A configuration that breaks either rule
is refused where it is read, naming the two links and what to change.

A command link's sender may be written with port ``0`` -- ``tcs_cmd.send:
"127.0.0.1:0"`` -- to take commands from any port of that host, each answer
still going back to the port its command came from. Yamcs needs it, sending
its commands from a port the system chooses.

A Yamcs ground station needs a container in its mission database for every APID
the vehicle sends down, a command for every APID it sends up, and a link on
every port. ``python/tcsprotocol/yamcs.py`` works all of them out of the
configuration, as ``tcsprotocol`` counts the APIDs, so none is written by
hand and a node added to the configuration is in Yamcs's mission database as
soon as it is regenerated:

* the beacon's container, ``BeaconPacket``, and the answers',
  ``AnswerPacket``, restricted to ``beacon.apid`` and ``tcs_cmd.apid``, and
  ``Connect`` on ``tcs_cmd.apid``;
* of the node commands the template states -- ``QueryThreads``,
  ``QueryConsolidator``, ``QueryStatus`` and ``SetNode`` -- the ground
  station's own, on
  ``tcs_cmd.apid``, and no others. Each ground station names those it has,
  its own list, ``NODE_COMMANDS`` in each example's program, which
  ``tcsprotocol.yamcs.node_commands`` checks; one that has none has no node
  command link in its instance either, nothing being there to carry;
* a command for each ``gateway_yamcs`` node, on its ``apid_base``: the
  command of the nodes' interface document, where every node its data goes
  to has the same one (see below); otherwise named after the node, carrying
  its ``Data`` argument whole, ``DataBits`` saying how many bits it is;
* for each source drawn into a ``gateway_yamcs`` node, and each device
  nothing touches, a container ``<node>Packet`` on its APID, holding the
  fields of its interface document's container, where its type has one,
  and otherwise a parameter named after the node of the type the
  configuration says its data are, as tcs-moc's plot window and the F´
  bridge read it: a compute node's value a float in its unit (``K``,
  ``V``, ...), read from its four bytes through a calibrator, with the unit
  in a ``UnitSet``; a thermostat's decision a boolean, read from its ``1``
  or ``0``; a GPIO device's lines read for their levels with no edges a
  record for each line, in the order of its offsets --
  ``<node>_line<offset>_time``, ``_offset``, and ``<node>_line<offset>``,
  the level, a boolean from its 32-bit word; and any other node's data
  binary, what follows the header, whole. (A source drawn into two such nodes gets one for each, named
  ``<node>_to_<gateway>``);
* a link on the command link, on the beacon, to each ``gateway_yamcs``
  node's ``address`` and ``port``, and on each port a source's data arrives
  at.

A consolidator's datum reaches Yamcs as any node's does, on its own port
and under its own APID, and Yamcs decodes it: its container is the one the
configuration's own XTCE gives it, the count it is sent after, its members
of a fixed width, and then each string or bytes with its count, each a
parameter named ``<consolidator>_<input>`` -- ``housekeeping_sun`` -- of the
input's type. Its inputs have no containers or links of their own.

What does not depend on the configuration -- the header, the beacon's and the
answers' layouts, which it takes from ``tcsprotocol/xtce``, and CONNECT --
is ``python/tcsprotocol/yamcs.xtce``, to which the generated parts are
added. A node whose name XTCE does not allow, or that is a name the mission
database already has, is refused, naming the node, as is an APID used twice.

A node type may have an *interface document*: XTCE that states what a node
of the type takes from the ground and gives back. The ``ping`` type has
one, ``tcsprotocol/xtce/ping.xtce``, which lays a ping out field by field --
the prefix ``ping #``, the count ended by a space, the seconds ended by a
point and nine digits of nanoseconds -- and its answer as the same, a
space, and the vehicle's time. The document goes with the type, not with a
configuration, so nothing in a configuration names it; it is the ground's,
like every XTCE document, and the vehicle answers pings as it always has.
Its command (``Ping``, with ``Count``, ``SentSeconds`` and
``SentNanoseconds``) and its container's parameters (``ReplyCount``,
``ReplySentSeconds`` and the rest) are copied into the mission database
under the document's names, the command behind the header. Only what the
copy says the same is copied: strings, integers and binary values of a
fixed size or ended by a character, and entries one after another; a
document that says more is refused, naming what. Yamcs's web interface
then shows a ping and its answer as text.

The mission database is written as the fixed part is, two spaces to a
level, and no line of it wider than 80 columns: an element whose start tag
would be wider has one attribute on each line, each under the first.
``examples/ping-yamcs/ping_yamcs.py`` writes a Yamcs instance with it: see
`The ping-yamcs example`_.

Configurations kept on board
----------------------------

A vehicle may keep configurations of its own, beside the one on its
command line, and a restart may name any of them, by its checksum:

.. code-block:: yaml

   tcspecial:
     configurations: "/var/lib/tcspecial/configurations"
     configurations_kept: "2"
     load_trials: "3"

``configurations`` is the directory they are kept in, each in a directory
named by its checksum, its tree. In it, the top file is named by the
checksum too, ``<checksum>.ytcs`` or ``<checksum>.xtcs``, and each file it
includes is where its include name, read from the top file's directory,
puts it. An include may climb out of that directory with ``..``, so the top
file is kept as far down its tree as its includes climb: one directory
named ``top`` for each ``..`` the furthest of them goes above it. The
thermostat example, which includes ``../thermostat-common/thermostat``, is
kept as

.. code-block:: text

   <checksum>/top/<checksum>.ytcs
   <checksum>/thermostat-common/thermostat.ytcs

and one whose includes are all beside it as ``<checksum>/<checksum>.ytcs``
with its includes beside that. The checksum takes in the include names as
they are written, so it says the shape of the tree as well as what is in
it. Left out, the vehicle keeps none, and a restart may name only the
configuration it runs. A part of an include name must not begin with a
dot, unless it is ``..``, and its last part must not be the checksum.
A checksum is computed again each time its configuration is loaded, and
one whose checksum is not its name -- cut short as it was written, or
damaged -- is not loaded, nor is one whose top file is not as far down
its tree as its includes climb, which would read a file from outside it.

To put one there, on the ground or at first provisioning, check and keep it
with tcs-verify:

.. code-block:: text

   $ tcs-verify --keep=/var/lib/tcspecial/configurations vehicle.ytcs
   vehicle.ytcs: sha256 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef, kept as
   /var/lib/tcspecial/configurations/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef.ytcs

It keeps nothing that has an error, writes nothing for a checksum already
kept, and makes the files it writes read-only. Making the directory
read-only, or immutable, once every configuration is in it is the
provisioner's to do. In flight, which configurations the vehicle holds
is managed from the ground, outside tcspecial: tcspecial transfers no
files.

Which configuration a start runs is the top of the *configuration stack*,
which the state file keeps, and the start says which in its startup summary
and its log. The bottom is the configuration on the command line, which is
not written in the state file and is never popped. A ``Connect`` carrying a
configuration's checksum pushes it, unless it is the top already, and a
restart pushes the configuration it names. When a child fails -- a top
that will not load or check, a vehicle that crashes -- the supervisor pops
the top and starts a child on the one beneath, the last one the ground had
heard. The supervisor also counts the children started on the top, in the
state file, and pops a top that has had ``load_trials`` of them, three
where it is not said, without a matching ``Connect``: a power cycle or a
hang gives no failure to see, and the count still gives such a
configuration up. A matching ``Connect`` sets the count back to nought. A
state file that is missing or damaged names nothing, and the start runs
the one on its command line. ``state_file``, ``configurations`` and
``load_trials`` are always the command line's configuration's, whichever
configuration runs.

The state file is a few lines of text, the stack from the bottom up, one
``stack`` line for each configuration above the command line's, then the
top's count and, after a restart is taken, ``next_start commanded``, and
last a CRC of everything before it:

.. code-block:: text

   # tcspecial's state, which it writes on every start: do not edit.
   stack 0123456789abcdef0123456789abcdef
   trials 1
   crc16 0x1a2b

Software outside tcspecial may push and pop the stack -- a mission's own
tools, provisioning -- by changing this file while it holds an exclusive
``flock`` on the file beside it named with ``.update`` added, as tcspecial
does (``flock state.update -c ...``), and writing the new file beside the
old and renaming it over, with its CRC -- the CCSDS CRC-16, which the CRC
catalogue calls CRC-16/IBM-3740, of every byte before the ``crc16`` line,
written ``0x`` and four hex digits; the supervisor reads it afresh
before every child. What is pushed must be a configuration the vehicle
holds.
``configurations_kept``, two where it is not said, is the fewest the
vehicle is to keep, which nothing removes below; nothing in flight removes
configurations yet.

Consolidators
-------------

A consolidator sends several readings to the ground as one datum, so that
what belongs together arrives together: one datum arrives whole or not at
all, where several packets may half arrive. It is a compute node, ``function:
consolidator``:

.. code-block:: yaml

   vehicle:
     - type compute:
         - compute: housekeeping
           function: consolidator
           defaults: [sun=65535, wheel=0, battery=255]
           send: [all_new, interval]
           interval: "2 s"
           world-in: [sun, wheel, battery]
           world-out: [gateway.housekeeping]

``world-in`` names its inputs, each linked from one node's ``world-out``, at
least two. Each may be of any type a link carries, the type of the node
linked to it. The datum is a structure of them in that order: every input of
a fixed width at its own offset, each encoded as on any link, and after them
each string or bytes, as a count of its bytes -- one byte for a most up to
255, two up to 65,535 -- and the bytes. It may go to a gateway, a log or a
tee, and nothing else. ``tcs-verify --summary`` shows its layout.

``send`` says when it sends, any of ``all_new``, as soon as every input has
a reading it has not sent; ``interval``, every ``interval``, where any input
has; and ``moc``, whenever anything arrives at its ``moc-in``, new or not.
``all_new`` alone is refused, since one input that stopped would stop it for
good. The ground may set ``interval``.

``defaults`` gives every input a value, one entry ``input=value`` for each,
written as a value of the input's type is: a whole number in decimal, a
value in its unit, ``1`` or ``0`` for a boolean, a structure as
``name=value`` pairs, a string in quotes and bytes in hexadecimal in square
brackets, ``""`` and ``[]`` being empty. In XML each is an element of its
own, ``<defaults>sun=65535</defaults>``. A YAML entry with square brackets
in it is quoted, ``"data=[de ad]"``, or YAML reads a list inside the list.
A default that is not a value of its input's type, an entry for no input
and an input with no entry are refused where the configuration is read.

What defaults mean
^^^^^^^^^^^^^^^^^^

Defaults are what let a consolidator always send: it never waits for an
input that has nothing, so one silent sensor cannot stop the datum. What
goes down for each input is plain:

* **Until its first reading, its default.** Choose a default no reading
  can be -- 255 for a charge of 0 to 100, -1 for a count -- and the ground
  can see that the sensor has never reported. A default a reading can
  equal, such as a wheel's 0 at rest, cannot be told from that reading.
* **After that, its latest reading, held** until another arrives. A sensor
  that stops shows its last reading, not its default, for as long as it is
  quiet.
* **Only the latest.** Readings that arrive faster than the consolidator
  sends replace one another, and only the last of them goes down. A source
  whose every reading matters is linked to the gateway as well, which
  ``tcs-verify --summary`` points out as sent twice.

The datum carries values and nothing about them, so whether a reading is
new, how old it is and whether its sensor is healthy are said, where they
matter, by inputs of your own: a node that works out what you want said --
an app node, a ``process`` -- linked to the consolidator as any input is,
which puts it in the datum beside the reading it is about. `The consolidator
example`_ does this for its battery: ``battery_age`` sends how many seconds
it has been since the battery last reported. The counts
``QUERY_CONSOLIDATOR`` answers say how often each input went down held or
with its default, without costing the link anything until asked.

How many inputs a consolidator may have
---------------------------------------

Every configuration states the most inputs one consolidator may have:

.. code-block:: yaml

   tcspecial:
     max_consolidator_inputs: "32"

It is required, and has no default: a configuration that has not been asked
how large a consolidation may grow has not answered it. It is at least 2,
the fewest a consolidator has. 32 is suggested, and more readings than that
are better served by a second consolidator than by a larger one. One with
more inputs than this is refused where the configuration is read; and
tcspecial itself packs at most 256, so one with more than that, which only a
setting above 256 lets through, is refused as tcspecial starts.

What a consolidator has sent is asked with ``QUERY_CONSOLIDATOR``, on the
node command link, naming it by its node id: the datums it has sent in all
and those each trigger sent -- ``all_new``, ``interval`` and ``moc``, a
datum two triggers sent in one pass counting under both -- the readings it
has refused for not being of their input's type, and, for each input, how
many datums it went into held and how many with its default. How many it
went into new is the datums sent less those two. One answer tells of up to 32 inputs and
says how many there are; ask again from where it stopped for the rest.
``TcsClient::consolidator`` in tcsmoc reads them all;
``tcs_client_query_consolidator`` asks from C and C++, an answer at a time
of up to ``TCS_INPUTS_PER_ANSWER`` inputs; and a Python station that
reaches tcspecial through Yamcs asks with
``tcsmoc.yamcs_ground.query_consolidator``, which has Yamcs send the
mission database's ``QueryConsolidator``, where the station names it among
its node commands. A node that is not a consolidator
is answered ``InvalidParameter``.

Thread stacks
-------------

tcspecial runs a thread for each node, and one each for its commands, its
beacons, its signals and, where it keeps a log, segsend. A device's link to
the ground has no thread: the main thread sends what it is given. Each
node's thread is given ``thread_stack`` bytes of stack, the running
configuration's:

.. code-block:: yaml

   tcspecial:
     thread_stack: "65536"

Left out, it is 65536, 64 KiB. Less than 32768, 32 KiB, is refused: a
thread that overflows its stack aborts tcspecial, and the deepest node
thread its tests run reaches 26 KiB. The startup summary says what each
node's thread was given. tcspecial's own threads are given stacks of
their own, whatever the configuration says: 32 KiB for signals and for
segsend, and 64 KiB for beacons and for commands. The main thread's
stack is set as the process starts, by ``ulimit -s`` or a systemd unit's
``LimitSTACK``.

How deep each thread has been
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

What a vehicle's nodes need is best learned from the vehicle. tcspecial
measures how deep each of its threads has been into its stack since it
started, and ``QUERY_THREADS`` asks it, on the node command link: the
answer gives each thread's role -- ``main``, ``signals``, ``commands``,
``beacons``, ``segsend`` or ``node`` -- the id of the node
it belongs to, the stack it was given and the most of it it has used, a
little more than it used and never less. One answer tells of up to 32
threads and says how many there are in all; ask again from where it
stopped for the rest. ``TcsClient::threads`` in tcsmoc reads them all, and
``tcs_client_query_threads`` in the C/C++ library reads one answer.

Set ``thread_stack`` from the deepest node thread a vehicle has reported
after it has run through what it does in flight, with room to spare: twice
is what the default leaves over what the tests reach.

Where the memory is
^^^^^^^^^^^^^^^^^^^

The same answer says where what tcspecial maps is: its own program, the
libraries, the first thread's stack, and the allocator's heap -- what is
in use, what is free, and blocks large enough to be mapped on their own --
and, with each node's thread, what of the heap that node made as it was
built and still holds. ``tcsmoc::memory::Breakdown`` puts these together,
with the threads' stacks summed and what is left over as ``other``, so
that the parts add up to what is mapped; tcs-moc's Threads window shows
it, ``tcsmoc.memory.breakdown`` gives it in Python, and the C/C++
library's ``tcs_memory`` and ``tcs_thread`` carry the figures. A vehicle
whose mapped memory has grown can be traced to the part that grew, and a
node that built more than it should to the node. `tcs-memory
<tcs-memory.html>`__ holds these figures to baselines committed with the
tree, and warns when they grow.

Managing memory
---------------

tcspecial is meant to run for months without a person nearby, so it takes
all the memory it will need as a configuration starts, and holds on to it.
This section says what that means for the rest of the vehicle, when
tcspecial needs memory beyond what it holds, and how to see how much it and
the system have.

What locking memory means
^^^^^^^^^^^^^^^^^^^^^^^^^

Linux does not keep all of a program's memory in RAM all the time. Memory
a program has not used for a while may be moved out: written to swap, or,
for the program's own code, dropped and read back from its file when it is
next needed. A program that touches memory that was moved out stops until
Linux has brought it back, which may take a long time, and on a system that
is short of memory may not be possible at all, in which case the kernel ends
a process to make room.

Locking memory tells Linux to keep every page of a program's memory in RAM
for as long as the program runs. tcspecial locks its memory as each
configuration starts (see `Locking memory`_).

What locking gains:

* tcspecial never stops partway through a pass to wait for memory to be
  brought back, so its timing does not depend on what else the vehicle is
  doing.
* A vehicle short of memory finds out as a configuration starts, when the
  configuration fails to start and the one beneath it is tried, rather than
  hours later, partway through a pass.
* Nothing that runs later can take tcspecial's memory away from it.

What locking costs:

* Locked memory is not available to anything else on the vehicle for as
  long as tcspecial runs, even the parts tcspecial seldom uses, such as the
  code that reports errors.
* Linux limits how much memory a program may lock, so the limit has to be
  raised for tcspecial (see `The limit`_).
* All of tcspecial's code counts, whether or not it runs. That is why
  tcspecial does not read configuration files itself: the code that does is
  in a separate program, tcsload, which is described next.

Reading a configuration takes memory of its own
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

tcspecial does not read its configuration files itself. tcsload, a program
installed beside tcspecial, reads and checks the configuration and hands
tcspecial the result. tcsload runs for a fraction of a second. While it runs
it needs memory of its own, about 4 to 5 MiB for the shipped examples, and
that memory is given back to the system when it ends. tcsload does not lock
its memory.

tcsload runs at these times:

1. When tcspecial starts: once in the supervisor, the process that was
   started, and once in the child the supervisor starts to run the nodes.
   The two run one after the other, not at the same time.
2. When the supervisor starts a new child, after a RESTART or after a child
   has stopped: once, in the new child.
3. When a RESTART is checked, just before it is taken: once, while the
   configuration that is running goes on running with all its memory
   locked.

.. warning::

   **Restarting onto a configuration needs memory beyond what tcspecial
   holds.** As a RESTART is checked, tcsload runs beside a tcspecial whose
   memory is all locked, so the vehicle needs about 5 MiB available on top
   of what is in use. Where it is not there, tcsload fails and the RESTART
   is refused: the ground is answered ``NotFound``, as it is for a
   configuration that cannot be loaded, the vehicle's log says why, and
   the configuration that is running goes on running. Where the RESTART is
   taken, the new configuration starts in a new child, which locks what
   that configuration needs: a configuration with more nodes or larger
   buffers locks more than the one it replaces.

   Before commanding a RESTART on a vehicle that is short of memory, check
   how much memory it has available (step 3 below). It should be at least
   5 MiB, plus whatever more the new configuration locks than the running
   one, with room to spare: twice that is a reasonable margin.

When tcsload fails, tcspecial says why on its error output and in its log,
beginning with the file it was reading. The messages that mean the vehicle
is short of memory say so:

.. code-block:: text

   examples/ping/ping.ytcs: tcsload, which reads configurations for
   tcspecial, was ended by signal 9, which is what the kernel ends a
   process with when the system is out of memory: ...

What to do about it: find what else on the vehicle is using memory (step 3
below), stop or shrink it, and try again; or run a smaller configuration.
Where tcspecial is run by a systemd unit that sets ``MemoryMax=``, tcsload
counts against that limit too, since tcspecial starts it, so the limit must
leave room for it.

How to see how much memory is in use
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

Each of these is read on the vehicle, from a shell. The figures shown are
from a release build running the ping example on a desk; a vehicle's will
differ.

1. **Find tcspecial's two processes.**

   .. code-block:: sh

      ps -o pid,ppid,rss,cmd -C tcspecial

   You should see two lines. The child, which runs the nodes and holds the
   locked memory, is the one whose ``PPID`` is the other's ``PID``:

   .. code-block:: text

          PID    PPID   RSS CMD
       483789       1  3996 tcspecial examples/ping/ping.ytcs
       483792  483789  5720 tcspecial examples/ping/ping.ytcs

   ``RSS`` is in KiB. If you see only one line, the supervisor is between
   children, or tcspecial has stopped: look at its log.

2. **See how much the child has in RAM, and how much of that is locked.**
   Put the child's ``PID`` in place of ``483792``:

   .. code-block:: sh

      grep -E 'VmRSS|VmLck' /proc/483792/status

   .. code-block:: text

      VmLck:      5744 kB
      VmRSS:      5720 kB

   ``VmRSS`` (resident) is how much of the child's memory is in RAM now.
   ``VmLck`` (locked) is how much Linux may not move out. For a tcspecial
   that locked its memory the two are nearly the same. A ``VmLck`` of 0
   means it is running unlocked: its startup summary says why, on the line
   that begins ``memory:``.

3. **See how much memory the whole system has, and how much is
   available.**

   .. code-block:: sh

      grep -E 'MemTotal|MemFree|MemAvailable|Mlocked' /proc/meminfo

   .. code-block:: text

      MemTotal:       32534796 kB
      MemFree:         5544128 kB
      MemAvailable:   18988440 kB
      Mlocked:            5840 kB

   * ``MemTotal`` is all the RAM Linux has to give out.
   * ``MemAvailable`` is how much more Linux could give to programs
     without moving anything out to swap. **This is the figure to check**
     before a RESTART: it must cover what tcsload needs and what the new
     configuration locks beyond the old one.
   * ``MemFree`` is RAM that holds nothing at all. Do not use it to judge
     whether there is room. Linux keeps copies of files in RAM that is
     otherwise unused, and gives that RAM up as soon as a program asks, so
     ``MemFree`` is often small on a healthy system; ``MemAvailable``
     counts that RAM.
   * ``Mlocked`` is all the memory every program on the system has locked:
     tcspecial's child, and anything else that locks. It can never be
     given to another program while those programs run.

   ``free -k`` gives the same figures in a table; its ``available``
   column is ``MemAvailable``.

4. **See where tcspecial's memory is, from the ground.** QUERY_THREADS
   asks tcspecial itself, over the node command link: how much it has
   mapped, how much is resident and locked, and the parts that add up to
   it -- its code, the libraries, each thread's stack, its heap. tcs-moc's
   Threads window shows the answer; so do the memusage example and
   `tcs-memory <tcs-memory.html>`__, which also says whether a build maps
   more than it did. See `Where the memory is`_.

Locking memory
--------------

tcspecial locks its memory into RAM: everything it has when it starts and
everything it makes after, with ``mlockall``. A buffer is then real from
the moment it is made, so a vehicle short of memory finds out while it
loads a configuration, not partway through a pass, when a buffer is first
written and the kernel has no page to give it. Only the tcspecial that runs
the nodes locks; its supervisor, the process that was started, does not.

The limit
^^^^^^^^^

Linux refuses a lock of more than the process's limit on locked memory, and
the lock covers everything the process has mapped -- its code, its
libraries, its threads' stacks -- not only what it has touched. A release
build running the ping example, with its two nodes, maps about 5.4 MiB, and
each node adds a little more than its threads' stacks, about 0.3 MiB for a
ping node. A debug build of this workspace builds tcspecial, the crates it
is built from and every library they use optimised for size, as a release
build is, keeping its debugging information, so that it locks too: about 7.6
MiB for the thermostat example and 7.9 MiB for a lander's. The limit many
desktop systems give is 8 MiB, which is enough for every shipped example in
either build, the landers' debug builds with little to spare.

Under systemd, the unit that starts tcspecial sets it; the one shipped with
tcspecial does:

.. code-block:: ini

   [Service]
   LimitMEMLOCK=infinity

Started from a shell, raise it in that shell before tcspecial starts:

.. code-block:: sh

   ulimit -l unlimited

A user who may not raise their own hard limit is given a larger one in
``/etc/security/limits.conf``, which takes effect at the next login:

.. code-block:: text

   youruser  -  memlock  unlimited

A figure smaller than ``unlimited`` will do, so long as it is more than
tcspecial maps: ``memory:`` in the startup summary says what the lock came
to, and a refused lock says both the limit and how much was mapped.

When the lock fails
^^^^^^^^^^^^^^^^^^^

A lock that fails does not stop tcspecial, in any simulation mode. The
failure is logged, and said in the startup summary as ``memory: not
locked:`` with the reason -- the limit, how much is mapped, and what to
change -- and the vehicle runs unlocked. Every beacon says so from then on,
in its memory flag, ``unlocked`` where it would say ``locked``, and the
ground stations' beacon panels show ``MEMORY NOT LOCKED`` after the flight
check (see `The beacon example`_). A vehicle that would not start for want
of a setting would be lost for want of it, and the ground, told in every
beacon, can decide what to do about it.

To see it on a desk, start tcspecial from a shell whose limit is smaller
than tcspecial maps:

.. code-block:: console

   $ (ulimit -l 1024; tcspecial examples/ping/ping.xtcs)
   memory: not locked: its memory cannot be locked into RAM (Cannot allocate memory (os error 12)): the limit on what it may lock is 1024 KiB and it has 5668 KiB mapped. ...

and a ground station watching its beacons shows ``MEMORY NOT LOCKED``.

What a release build's refusal says to do depends on the figures, since a
release build is made to lock within 8 MiB (8192 KiB):

* The limit is below 8192 KiB: give it at least that, ``LimitMEMLOCK=8M``
  in its systemd unit or ``ulimit -l 8192`` in the shell, as the example
  above would be told.
* The limit is 8192 KiB or more, and the build maps more than it: that is
  a fault in tcspecial, to be reported with the message.
* Neither: the system refused for a reason of its own, which the message
  gives in brackets.

Each also says ``--no-memlock``. A debug build is told something else: see
``--allow-debug-build`` below.

Once the lock has succeeded, everything made later is locked as it is
made, and memory that cannot be had -- a buffer a configuration needs, the
stack of the beacons' or the commands' thread -- ends tcspecial at once,
saying how many bytes it could not have, the most it may lock, and what to
change:

.. code-block:: text

   tcspecial: memory ran out: 65536 bytes could not be had, so this configuration cannot run here as it is. Its memory is locked into RAM, and the most it may lock is 8192 KiB. Give the configuration less to hold (a smaller thread_stack, fewer nodes); or raise the limit -- ...

In flight it ends with the bad status, and the supervisor
gives up that configuration for the one beneath it on the configuration
stack, which probably has fewer nodes and needs less, in a fresh process,
since what the failed one locked is not reliably given back. In a
simulated run it ends with the fatal status.

Any other thread that cannot be started -- a node's, the signals thread,
the one that runs ``segsend`` -- is logged, and tcspecial runs on
without it, with less to do: the node is left disabled until the ground
enables it, which tries its thread again; without the signals thread,
SIGINT and SIGTERM end tcspecial at once rather than in order; without
segsend's, the filled log segments stay where they are.

A thread that panics -- a fault in tcspecial, such as an arithmetic
overflow -- is another matter. In a node's operation the panic is reported
against the node and the pass goes on. In the commands', beacons',
signals' or segsend's thread, the child ends at once with the bad status,
after the panic's message, saying ``the beacons thread panicked`` or the
like, and the supervisor gives the configuration up for the one beneath it,
as for any child that fails: a vehicle that cannot be heard or commanded
is not left running. The beacons say
``ask-status`` while any of these is missing, and QUERY_STATUS says which
(see `The vehicle's status: QUERY_STATUS`_).

``--no-memlock``
^^^^^^^^^^^^^^^^

``--no-memlock`` runs tcspecial without the lock, in any simulation mode;
the startup summary says ``memory: not locked, as --no-memlock asks``.
Without it the memory is always locked, as it is in tcspecial's own tests
but for those of the window and of the lock itself. It is for a desk that
cannot be given the limit: memory that runs out is then found when a page
is first written, if at all, and is no test of whether a vehicle has enough.
Beacons say ``unlocked`` under it, as they do for a lock that failed.

``--allow-debug-build``
^^^^^^^^^^^^^^^^^^^^^^^

Flight software is always a release build, made with ``cargo build
--release``. A debug build, which ``cargo build`` makes without it, is
refused under ``simulate: none``, the flight setting:

.. code-block:: text

   tcspecial: this tcspecial is a debug build, which never flies, and this run is simulate: none, the flight setting: build tcspecial with cargo build --release, or, for a test on a desk, give --allow-debug-build

``--allow-debug-build`` lets it run there, for a test on a desk; its beacons
then say ``test``, as a debug build's always do. A release build refuses the
option. Under ``simulate: some`` or ``all`` a debug build runs without it.

A debug build maps about 1 MiB more than a release build, so on a desk whose
limit on locked memory is 8 MiB its lock may be refused. It then runs
unlocked, as any build does, and says what to do:

.. code-block:: text

   memory: not locked: its memory cannot be locked into RAM (Cannot allocate memory (os error 12)): the limit on what it may lock is 8192 KiB and it has 9100 KiB mapped. This is a debug build, which maps about 1 MiB more than a release build: build tcspecial with cargo build --release, or give --no-memlock to run without the lock

Release builds check integer arithmetic as debug builds do: an overflow
stops the operation, naming the line, rather than giving a value that has
silently wrapped. In a node's operation that is reported against the node,
and the pass goes on without it.

``--visual``
^^^^^^^^^^^^

tcspecial keeps every thread's allocations in one malloc arena, so that the
reservation glibc makes for each thread's own -- 64 MiB of address space
each, untouched but counted against the limit -- is not made. Built with
the window and run with ``--visual``, it does not: the window's memory has
no counterpart in flight, so a run with it is no measure of what a vehicle
maps, and its threads are given the arenas glibc gives them.

More than one tcspecial on a vehicle
------------------------------------

A vehicle may run several tcspecials at once, each on a configuration of
its own: one for each group of devices, say, so that a fault that ends
one leaves the others running, and each is restarted, rolled back and
commanded apart from the rest. Nothing in tcspecial is shared between them.
Each is a supervisor and its child, as `The supervisor and the
configuration stack <tcspecial-design.html#the-supervisor-and-the-configuration-stack>`__
in the design describes, with its own configuration stack, its own beacon,
its own command links and its own memory lock.

What each must have of its own
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

Two tcspecials cannot share anything one of them binds, opens or keeps:

* every socket either binds: ``tcs_cmd.recv``, ``device_command.dest_base``,
  ``beacon.send``, each device's and each gateway node's address, and, on a
  ground station on the same machine, ``tcs_cmd.send``, ``beacon.recv`` and
  each ``ground_base``;
* every device: a serial line, an I2C, SPI or IIO device, a GPIO line, an
  rpmsg channel, an address on a bus;
* ``state_file``, which holds the configuration stack;
* ``configurations``, the directory the configurations a RESTART may name
  are kept in;
* ``log.directory``, and each log node's directory;
* on a desk, where tcs-sim answers.

A named pipe, a socket file or a plain file two tcspecials name is allowed,
being a channel two processes may share by design, and so is a CAN
identifier or a raw IP protocol on one interface, which each tcspecial then
sees all of.

Checking a pair before they fly
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

``tcs-conflict`` says whether two configurations can run at once, naming
everything both want, with its file and line: see `the tcs-conflict
manual <tcs-conflict.html>`__. It compares a pair, so three tcspecials are
three pairs:

.. code-block:: console

   $ tcs-conflict devices-a.ytcs devices-b.ytcs
   $ tcs-conflict devices-a.ytcs devices-c.ytcs
   $ tcs-conflict devices-b.ytcs devices-c.ytcs

What it misses is caught as the second starts: a tcspecial locks its state
file and every device it opens, and a second given either is refused,
saying which, as is one whose socket is already bound.

Starting each
^^^^^^^^^^^^^

Each tcspecial is started on its own configuration, by a unit or a script
of its own. The shipped systemd unit, ``tcspecial.service``, starts one, on
``tcspecial.ytcs``; for each more, make a unit beside it, the same but for
the file it names:

.. code-block:: ini

   # /etc/systemd/system/tcspecial-b.service
   [Unit]
   Description=tcspecial: devices b
   ConditionPathExists=/etc/opt/tcs/tcspecial/devices-b.ytcs

   [Service]
   WorkingDirectory=/var/opt/tcs/tcspecial
   ExecStart=/opt/tcs/bin/tcspecial /etc/opt/tcs/tcspecial/devices-b.ytcs
   Restart=always
   RestartSec=1
   LimitMEMLOCK=infinity

   [Install]
   WantedBy=multi-user.target

Each locks its own memory, against its own limit, so ``LimitMEMLOCK`` is
set in each unit; the RAM they lock between them is the sum of what each
maps, which the vehicle must have.

From the ground
^^^^^^^^^^^^^^^

To the ground each tcspecial is a vehicle of its own: it beacons with its
own configuration's checksum, is matched by a CONNECT carrying that
checksum, and is commanded on its own links, by a station that reads its
configuration. So a ground station has one of everything for each
tcspecial: in tcsmoc, a ``TcsClient``, a beacon listener and a
``GatewayReceiver`` each; in the C/C++ library, a ``tcs_client`` and a
``tcs_configuration`` each. Nothing in them is shared between two, but for
the peer of a cFS software bus, of which there is one for each bus, which
every configuration on that bus shares. tcs-moc shows one configuration, so
two tcspecials are two tcs-moc windows.

Every tcspecial on a vehicle can be watched in one Yamcs: one Yamcs server,
with an instance for each tcspecial, each instance's links and mission
database generated from that tcspecial's configuration. An instance each,
because every tcspecial's answers are laid out by one mission database, whose
parameters two in one instance would share. Yamcs's web interface shows
every instance of the server. ``write_yamcs_instances`` in the Python
``tcsmoc.yamcs_ground`` writes such a server, and the memusage example
runs one: see `The memusage example`_. One Yamcs for the tcspecials of
several vehicles is not supported.

Which interface it is written for
---------------------------------

The section's ``interface`` says which commands the configuration is written
for, and every configuration states it:

.. code-block:: yaml

   tcspecial:
     interface: "f15fb48a4356b5fb0a946594c2429773"

It is the digest of the ``tcsprotocol/xtce/link.xtce`` a build was made from
-- the layouts of every command but the fixed ones (CONNECT, RESTART_ARM,
RESTART, QUERY_VERSION and QUERY_STATUS_VERSION) -- as 32 lower-case hex
digits. A build speaks only the interface it was made from, so
tcs-verify, tcspecial, tcs-moc and the libraries all refuse a configuration
whose ``interface`` is not their build's, saying both digests: a vehicle reading
commands with other layouts than the ground's would be doing whatever each
command happened to mean to it.

To find the value, ask the build that is to fly it:

.. code-block:: text

   $ tcs-verify --interface-digest
   f15fb48a4356b5fb0a946594c2429773

The same digest is the last field of every beacon that build's tcspecial
sends, so a person with only a packet capture can read it there too.

To write it into a configuration, rather than copy it by hand, give the
configuration to the build that is to fly it:

.. code-block:: text

   $ tcs-verify --set-interface vehicle.ytcs vehicle.xtcs
   vehicle.ytcs: interface set to f15fb48a4356b5fb0a946594c2429773, from 0123...
   vehicle.xtcs: interface is f15fb48a4356b5fb0a946594c2429773 already

It changes that one value -- or adds the attribute where the section has
none -- and leaves every other byte of the file as it was, comments,
layout and its character encoding included (see `Character encodings`_); a
file that is right already is not written. After a
change to ``tcsprotocol/xtce/link.xtce``, ``make set-interfaces`` does it to
every configuration shipped in the tree. The
configuration's checksum covers ``interface``, so a vehicle and a ground
station whose checksums match are reading the same interface as well.

Every digest you will see on the link stands for ``link.xtce``: the beacon's
last field is its digest, and the checksums in the beacon, in CONNECT and its
answer, and in RESTART_ARM and RESTART are configuration checksums, which cover
``interface``. None covers ``tcsprotocol/xtce/fixed.xtce``, where the fixed
commands are laid out, or ``tcsprotocol/xtce/beacon.xtce``, where the beacon
is. Each is the same in every build, so there is nothing to compare, and a test
in ``tcsprotocol`` fails if either is ever changed. Nor does any cover
``tcsprotocol/xtce/ping.xtce``, the ping node's interface document, which is
the ping node's and not tcspecial's: a test in ``tcsprotocol`` holds it to
the code that writes and reads a ping instead.

What the ground is told: the configuration's own XTCE
-----------------------------------------------------

Beside each configuration is an XTCE document of its own, of its name with the
extension ``.xtce`` -- ``examples/thermostat/thermostat.xtce`` -- which says
what the vehicle flying it sends the ground. Each node whose data reaches the
ground, drawn into a gateway node or a device nothing touches, is a parameter
named after the node, of the type its ``world-out`` sends, in a container of its
own, ``<node>_packet``; the types are copied from
``tcsprotocol/xtce/types.xtce``. A ground station that reads XTCE is given
that one file, and adds to it how its gateway frames what it sends: the Yamcs
ground programs build Yamcs's mission database on it.

A string or bytes is sent the ground after a count of its bytes. Under Yamcs,
which decodes what it is sent by XTCE, the count is the 32 bits the document
states. Everywhere else it is in groups of seven bits, least significant first,
each in a byte whose top bit says another follows: one byte for a datum shorter
than 128 bytes, two for the longest. A ground program reading through tcsmoc
-- tcs-moc, the C library, the F´ bridge -- is given each datum without its
count; one reading a link's socket itself takes the count off, as
``python/tcsprotocol/count.py`` does, by the same Rust.

Nobody writes it by hand. tcs-verify writes it from the configuration, and
writes the same from either spelling:

.. code-block:: text

   $ tcs-verify --xtce vehicle.ytcs
   vehicle.xtce: written from vehicle.ytcs

Commit it beside the configuration, and write it again whenever the
configuration changes. ``tcs-verify --xtce-check`` names each configuration
whose document is not what ``--xtce`` would write, and fails where there is
one. In the tree, ``make xtce`` writes every shipped configuration's, and
``make check`` fails while one is stale.

Where the links are
-------------------

Every address and port tcspecial and the ground use is yours to choose:
none is built in. Each is set in the configuration -- the ``tcspecial``
section and the gateway node -- except tcs-sim's ``ready``, which is in the
simulator file. The ports this manual quotes are the
thermostat example's (``examples/thermostat/thermostat.ytcs`` and
``thermostat-sim.yaml``), and a mission picks its own, usually to suit a
firewall.

.. figure:: tcs-ports.svg
   :width: 100%
   :alt: tcs-sim at the left, tcspecial in the middle as a supervisor and
         the child it starts, tcs-moc at the right. Five UDP links join
         tcspecial and tcs-moc: commands and responses on tcs_cmd, device
         commands on device_command, beacons on beacon, device telemetry
         on device_telemetry, and the gateway's data from the gateway
         node's address to its ground_base. tcs-moc asks tcs-sim at the
         simulator file's ready address whether its devices are made.

   The programs and the links between them, with the attributes that set
   each end and the thermostat example's ports. "+id" is a node's id added
   to the base, giving each node a port of its own.

.. list-table:: Every link, and where its two ends are set
   :header-rows: 1
   :widths: 18 27 27 9 19

   * - Link
     - The vehicle's end
     - The ground's end
     - Example ports
     - What it carries
   * - Commands
     - ``tcspecial: tcs_cmd: recv``
     - ``tcspecial: tcs_cmd: send``
     - 4000, 4100
     - Commands up, and their responses down
   * - Device commands
     - ``tcspecial: device_command: dest_base``, plus the node id
     - ``tcspecial: device_command: source_base``, plus the node id
     - 4200, 4300
     - Commands to an app node, up
   * - Beacons
     - ``tcspecial: beacon: send``
     - ``tcspecial: beacon: recv``
     - 5550, 5650
     - The vehicle's beacons, down
   * - Device telemetry
     - ``tcspecial: device_telemetry: source_base``, plus the node id
     - ``tcspecial: device_telemetry: dest_base``, plus the node id
     - 6000, 6100
     - Each device's own data, down
   * - The gateway's data
     - The gateway node's ``address``
     - The gateway node's ``ground_base``, plus the node id
     - 5000, 5100
     - What the nodes drawn into the gateway produce, down
   * - tcs-sim ready
     - The simulator file's ``tcs-sim: ready``
     - --
     - 7907
     - tcs-moc asking whether tcs-sim has made its devices

Five of the section's attributes are a host and a port written together, as
``address:port``, and most of them sit in a subsection with the rest of what
they are about:

.. code-block:: yaml

   tcspecial:
     tcs_cmd:
       recv: 0.0.0.0:4000
       send: 127.0.0.1:4100
     device_command:
       source_base: 127.0.0.1:4300
       dest_base: 0.0.0.0:4200
     device_telemetry:
       source_base: 0.0.0.0:6000
       dest_base: 127.0.0.1:6100

``tcs_cmd`` is the spacecraft command link, which is one conversation and two
sockets. ``tcs_cmd.recv`` is tcspecial's own: it receives commands about the
spacecraft there and sends its responses from there, a response going back out
of the socket its command arrived on. ``tcs_cmd.send`` is the MOC's own, which
it sends those commands from and receives the responses on. Both ends are in
one file because both ends read this file, and two places to say one thing is
one place for them to disagree.

``device_command`` is where each device is commanded, and it has two bases
for the same reason ``device_telemetry`` does: the link has two ends. A
device's socket on each side is that side's base plus **the device's own
id**, so a set of four devices based at 4300 and 4200 is commanded from 4300
to 4303 on the ground and takes those commands on 4200 to 4203 aboard.

Simple devices -- hardware or a socket that tcspecial reads or drives -- do
not use device commands. What a simple device is configured with is in the
tcspecial configuration file, and it is not changed while tcspecial is
running. At present only applications, the devices and vehicle nodes that are
programs of their own, use the ``device_command`` values.

Both ends come out of the file, including the host: this is the one link the
address box does not move. Every device command link is written down at both
ends so that tcspecial can refuse a device command that came from anywhere
else, which is the same rule the other three links are held to.

It was one socket for all of them, ``device_interface``, which worked and
left two things undone. Nothing said which socket the ground sent from, so
tcspecial could not be told what a device command should come from; and one
socket meant one queue, so a command about a slow device was ahead of a
command about a quick one.

``device_telemetry`` is where each device's own data link is, and it has two
bases because the link has two ends. Every device has a UDP interface for
exchanging data with the ground; tcspecial binds its end at
``device_telemetry.source_base`` plus **the device's own id** -- the position
its name has among the names of the configuration's nodes, counting from
nought -- and the MOC binds
its end at ``device_telemetry.dest_base`` plus the same id. So a set of four
devices based at 6000 and 6100 has tcspecial at 6000 to 6003 and the ground at
6100 to 6103.

Both ends come out of the one file both ends read, so neither has to be told
the other's: tcspecial sends a device's telemetry to the end the MOC binds,
from its first datagram, and the MOC sends nothing on that link at all.

It did have to be told. The ground's end used to be whatever port the system
chose, so nothing said where it was, and the MOC taught tcspecial by saying
hello -- an empty datagram to every device, once a second, because Enable and
Disable rebind the handler's socket and what it had learnt went with it. A
ground station that said hello once was silently cut off by the next Enable.
Naming the ground's end ended that, and with it the only traffic the MOC sent
on its own.

That is why a device entry states no address for its ground link. It used to
state ``oc_address`` and ``oc_port``, which for forty devices was forty
chances to repeat a port -- and a repeated port is two devices whose data
arrives interleaved, each reporting part of the other's stream as though it
were the whole. One base and one arithmetic rule cannot be written
inconsistently. A base so high that the devices counted from it would pass
65535 is refused by name while somebody is reading the file.

An address and a port are one attribute apiece for the same sort of reason:
two things only ever used together are one fact about a configuration, and
writing them apart invites a file that states one and not the other. Each is
split at its last colon, so whatever a host is called the port is the part
after it. None of them states a protocol and none can: every link here is UDP,
and an attribute for it would be one that could say something untrue.

All three are required of every command interpreter configuration, with no
defaults: beacons are how the ground knows the spacecraft is alive, and a
configuration that has not been asked where to send them has not answered.
``tcspecial.ytcs`` states them too, and a set's section wins over it; the
file's are what place a set whose configuration states no section at all.

``beacon.send`` is where beacons come from: tcspecial makes the socket it
sends them on out of it, binding that address and port, so every beacon leaves
from there. ``beacon.recv`` is where they are received: tcs-moc makes the socket
it receives them on out of it, binding that address and port, and it is where
tcspecial sends. Both are an address and a port, like the links above, and both
ends read both of them out of the same file -- which is how the two come to
name one pair.

Beacons went to a multicast group, with a second attribute naming the local
interface to join it on. That bought something real: any number of ground
stations could listen without being named, which a unicast beacon cannot offer,
a port being bindable once. It cost two things to get right -- a group address
that is nobody's, and an interface attribute whose being wrong lost every
beacon in silence, there being nothing to report when a datagram is simply not
joined for. One stated sender and one stated listener is what a configuration
can say plainly, and what a firewall rule or a capture filter can be written
against beforehand. A mission that needs more than one ground station listening
sends to a relay that fans the beacons out, which is a thing somebody
configured rather than a thing the network did silently.

``127.0.0.4:5550`` and ``127.0.0.3:5650`` are what the thermostat example
states, both programs being run on one machine; a real ground link names the
interface facing it on each end.

Tcs-moc reads both addresses from the configuration tcspecial reads, the same
way, so moving a beacon moves both ends of it -- and so does moving a command
link, which both ends read from the same ``tcs_cmd`` and ``device_command``.

Tcspecial says both as it starts, on the terminal:

.. code-block:: console

   5000 ms beacon: 127.0.0.4:5550 to 127.0.0.3:5650

``-q`` or ``--quiet`` leaves that startup summary unsaid -- the file, the
nodes, the build and digest, the log, the beacon and the command addresses --
and logs warnings and worse rather than information. It is for a program that
starts tcspecial to show something else: the examples' ground stations start
it quiet unless they are given ``-v`` themselves. What stops a start is said
either way.

.. code-block:: console

   $ tcspecial --quiet examples/ping/ping.xtcs

``tcspecial --help`` lists every option. The run targets of the
Makefiles start tcspecial locking its memory, as it does by default; on a
desk whose limit on locked memory is too small, ``NO_MEMLOCK=1`` has them
give it ``--no-memlock``, and the examples' ground stations, the ping and
the Yamcs ones, and the beacon example take ``--no-memlock`` themselves:

.. code-block:: console

   $ make -C examples run-thermostat NO_MEMLOCK=1

A beacon address tcspecial cannot bind, or a ``beacon.recv`` that names no
address, stops it before it starts, saying which setting to change: a vehicle
flying without beacons is one the ground cannot tell from a dead one.

Where the logs' segments go
---------------------------

A log -- the telemetry log under ``log.directory``, or a ``log`` node -- is
written in segment files, and each one that fills is handed to a program
called ``segsend``, beside tcspecial's own executable, with the segment's file
name as its one argument. By then the name has ``.segsend`` on the end, which
takes the file out of the log. tcspecial runs one ``segsend`` at a time, in
the order the segments filled, and does not wait for it in the main loop.

The ``segsend`` that ``cargo build --workspace`` builds, and the
``tcspecial-test`` package installs, deletes the file it is
given, which is for testing. An argument starting with ``-`` is an option
to it, never a file: ``segsend --help`` says how it is run, an option it
does not take is refused, and ``--`` comes before a file whose name starts
with ``-``. A mission puts its own program in its place --
one that sends the file to the ground -- and that program must deal with the
file before it ends: tcspecial hands each segment over once. A segment left
with ``.segsend`` on its name when tcspecial stopped is handed over again at
the next start.

tcspecial looks for ``segsend`` at every start, whether or not the
configuration keeps a log, and the startup summary says what it found:

.. code-block:: console

   filled log segments: /opt/tcs/bin/segsend

A ``segsend`` that is not there, or that this user may not run, does not
stop tcspecial. It is said in the log and the startup summary, with what to
do about it:

.. code-block:: console

   filled log segments: no segsend: /opt/tcs/bin/segsend is not there: put the program that takes filled telemetry log segments there, ...

and the vehicle runs on. Each segment that fills is renamed out of the log,
``.segsend`` on its name, as ever, and left in the log directory, to be
handed over at the next start that has a ``segsend``. Every beacon's status
flag says ``ask-status`` while it is missing, and QUERY_STATUS says which
it is (see `The vehicle's status: QUERY_STATUS`_). A ``segsend`` that
cannot be started, or one that stops working while the vehicle runs, is
told of the same way, and one put back is found the next time a segment
fills. The log directory then grows as the log is written, so see
"Managing Storage Space" in tcslog's manual for what to do about the
segments it holds.

The vehicle's status: QUERY_STATUS
----------------------------------

Some of what is wrong aboard is wrong with something tcspecial runs beside
its nodes, not with a node. QUERY_STATUS asks for it. Its answer gives,
for each thing it answers for, an error number, ``0`` (``NoError``) where
nothing is wrong. There are three, in this order:

``segsend``
    The program each filled log segment is handed to: see `Where the logs'
    segments go`_. ``NoThread`` where the thread that runs it could not be
    started.

``signals``
    The thread that takes SIGINT and SIGTERM. ``NoThread`` where it could
    not be started: either signal then ends tcspecial at once, rather than
    stopping it in order.

``nodes``
    The nodes' threads. ``NoThread`` while any node's thread could not be
    started. Each such node is left disabled, and QUERY_NODE says which,
    its answer giving the node's thread as ``NoThread``;
    enabling it from the ground (START_NODE) tries its thread again, and
    the number goes back to ``NoError`` once no node is without one.

The error numbers are the same for everything QUERY_STATUS answers for,
and stated once, in ``tcsprotocol::status``, for tcspecial and every ground
station, and in ``tcsprotocol/xtce/link.xtce``, as ``ErrorNumberType``, for
a ground system that reads XTCE:

.. table:: QUERY_STATUS's error numbers

   =====  ==================  ================================================
    No.   Name                Meaning
   =====  ==================  ================================================
    0     ``NoError``         nothing is wrong
    1     ``NotFound``        the program is not there
    2     ``NotExecutable``   the program is there, and may not be run
    3     ``NotStarted``      the program is there, and could not be started
    4     ``Stopped``         what runs the program has stopped
    5     ``NoThread``        its thread could not be started, and the
                              vehicle runs without it
   =====  ==================  ================================================

A number is never given another meaning; a vehicle of a later build may
answer with one a station does not know, which the station shows as the
number.

A ground station does not have to ask all the time. Every beacon carries a
status flag, ``status-ok`` or ``ask-status``, which says ``ask-status``
while any error number in the status is not ``0``, and the beacon panels
show ``ASK STATUS`` after the flight check while it does. The flag stays
set for as long as the fault does, not until the status has been asked:
asking changes nothing aboard.

QUERY_STATUS goes on the node command link, with QUERY_THREADS, and is
taken only from a matched station. From Rust it is
``TcsClient::query_status``; from C and C++, ``tcs_client_query_status``,
with ``tcs_error_number_name`` and ``tcs_error_number_meaning`` to say a
number; and through Yamcs, the ``QueryStatus`` command, whose answer is the
``/TcsLink/Segsend``, ``/TcsLink/Signals`` and ``/TcsLink/Nodes``
parameters:

.. code-block:: console

   status: Success, segsend NotFound: the program is not there
   status: signals NoError, nodes NoError

The answer's layout has a number of its own, the *status version*, which
changes when, and only when, the layout does; a vehicle built later may
answer in a layout a station built earlier cannot read. So a station asks
QUERY_STATUS_VERSION first, and reads the answer by the layout it names. All
of the above do so for you. A station that meets a status version it does
not know refuses to read the status, and says so:

.. code-block:: text

   the vehicle's status version is 2, and this station reads only 1: a
   vehicle built after this station, whose status it cannot read -- use a
   station built from the vehicle's release or later

Use a ground station built from the vehicle's release, or a later one.

QUERY_STATUS_VERSION, and QUERY_VERSION, which answers with the vehicle's
build version (major, minor and patch), are fixed commands, like CONNECT:
they are answered at any time, before a CONNECT has matched the station as
after it, and their layouts never change. From Rust they are
``TcsClient::query_status_version`` and ``TcsClient::query_version``; from C
and C++, ``tcs_client_query_status_version`` and
``tcs_client_query_version``; from Python through Yamcs,
``tcsmoc.yamcs_ground.query_status_version`` and ``query_version``, and the
``QueryStatusVersion`` and ``QueryVersion`` commands, whose answers are the
``/TcsFixedQueries/StatusVersion`` parameter and the
``/TcsFixedQueries/Major``, ``Minor`` and ``Patch`` parameters.

``RUST_LOG`` sets the logging, which the Makefile leaves at ``info``; it
overrides the quieter default as well.

.. code-block:: console

   $ make runmocy RUST_LOG=debug
   $ RUST_LOG=tcspecial::ci=trace \
       cargo run --bin tcspecial -- tests/manual/thermostat.ytcs

Simulated, Dummy or Real Devices: ``simulate``
----------------------------------------------
Nothing in a configuration says whether a device is a real device, a dummy
device the kernel makes under a real device's name or a simulated device
tcs-sim makes, and ``/dev/i2c-7`` can be the kernel's I2C stub on one host
and a real bus on the next. So each run says which kind of run it is, in its
simulator file, as ``simulate`` in a ``tcspecial`` section, which tcspecial,
tcs-sim, tcs-moc and the ground stations all read:

.. code-block:: yaml

   tcspecial:
     simulate: all

``none``
    Every device must be a real device. This is the flight setting, and it
    is what a run gets with no simulator file, or one that states no mode.
``some``
    At least one device is a simulated or dummy device and at least one is
    a real device: a configuration being debugged against part of its
    hardware.
``all``
    Every device is a simulated or dummy device, so that nothing exercises
    hardware at all.

The run's simulator file is the one ``DEVICE_SIM_YAML`` names, and
otherwise the one beside the configuration, ``NAME-sim.yaml``. Every shipped
example's states ``all``, but for ``ping`` and ``ping-yamcs``, which run as
a flight does and state ``none``. Keep no simulator file beside a
configuration that flies: the file decides the mode, and nothing on the
command line does. ``--simulate``, which once gave the mode, is refused,
saying where it is stated now.

tcspecial decides for itself what each device is, from what is at the end
of its endpoint, before it opens anything, and says so as it starts:

.. code-block:: console

   simulation mode: all
     temp_1: hardware: /dev/i2c-1 is a real adapter (Synopsys DesignWare I2C adapter)
     line: a simulated device: /tmp/ttyS0 resolves to a pseudo-terminal, /dev/pts/3

A run whose devices the mode does not allow is refused there, each device
named with what it reaches, what is there, and what would satisfy the mode.

A device is a dummy device when its endpoint is one the scripts in ``bin/``
have the kernel make: an I2C bus whose adapter is the kernel's ``i2c-stub``,
a GPIO chip of ``gpio-sim``, a virtual CAN interface, an IIO sensor of
``iio_dummy``. It is a simulated device when its endpoint is one tcs-sim
makes: a path that leads to a pseudo-terminal, which is what tcs-sim makes
for a serial, SPI, rpmsg or IIO device, or a loopback ``sim_address``,
below. A synchronous HDLC line with no ``sim_address`` is always hardware,
and anything that cannot be told -- nothing at the path -- is taken for
hardware.

A ``network`` or ``device-file`` node is a real device under every mode,
and the mode does not count it: a socket or a file is the same node whether
tcs-sim answers at its far end or something else does, so there is nothing
to tell apart. tcs-sim answers there when the simulator file says
``simulate: true`` for it. A run whose only devices are of these types
satisfies ``none`` and ``all`` alike, and ``some`` never.

Four types have nothing in the operating system to simulate them
faithfully: an HDLC line has no virtual interface at all, and a
pseudo-terminal carries a SPI peripheral's, an rpmsg channel's or an IIO
sensor's bytes without its clock, its channel or its sysfs. Two more, the
temperature sensors ``i2c_tmass`` and ``spi_tmass``, are simulated as the
thermal mass they are fixed to. And the three GPIO types, whose dummy chip
needs root to make, may be simulated without it: tcs-sim answers for their
lines over UDP, see `A GPIO Device`_. A node of one of those types may give
``sim_address``, a loopback address and port. Under ``simulate: some`` or
``all`` tcspecial reaches it there over UDP instead of opening the device,
and tcs-sim answers there, a simulated device; under ``none`` the device is
opened, so the configuration that flies is the one that was tested:

.. code-block:: yaml

   devices:
     - type hdlc:
         - manufacturer unknown:
             - part unk-7:
                 - device: link
                   interface: hdlc0
                   standard: v35
                   clock_type: external
                   sim_address: "127.0.0.1:7950"

``tcspecial/tests/simulated-devices.rs`` flies ``examples/iio`` and
``examples/i2c`` so, each device given a ``sim_address`` and the test
playing tcs-sim there, and checks that what the device sends reaches the
ground; a plain ``cargo test`` runs it, since nothing in it needs root.

The Makefiles' run targets give no mode: each program reads it from the
simulator file, so a run in another mode is a simulator file that states it,
named by ``TCSPECIAL_SIM_FILE`` or ``DEVICE_SIM_YAML``:

.. code-block:: console

   $ make runmocy TCSPECIAL_SIM_FILE=mine-some-sim.yaml

Choosing a simulated or a dummy device: ``reach``
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
**Not built yet.** This is how it will work, and the design is in `How a
Simulated Device Is Reached
<tcspecial-design.html#how-a-simulated-device-is-reached>`__. Until it is
built, a device is moved to UDP by giving ``sim_address`` in the
configuration, as above.

Many devices can be stood in for two ways on a desk, and it helps to know
what each one tests.

**A simulated device** is made by tcs-sim. tcs-sim is the device: it
answers tcspecial itself, over UDP at a loopback address, or, for a few
types, through a pseudo-terminal it makes. Nothing needs root, and tcs-sim
sees every transfer tcspecial makes.

**A dummy device** is made by the kernel, by a script in ``bin/``, which asks
for root: an I2C bus of ``i2c-stub``, a GPIO chip of ``gpio-sim``, an IIO
sensor of ``iio_dummy``. tcspecial opens it in ``/dev`` exactly as it
opens the hardware, with the same system calls, and tcs-sim keeps what the
device holds up to date: the stub's registers, the chip's lines. There is
no UDP between tcspecial and tcs-sim: the kernel's device is all the two
share.

.. table:: Simulated and dummy devices compared

   +-------------------------+---------------------------+---------------------+
   |                         | Simulated device          | Dummy device        |
   +=========================+===========================+=====================+
   | Made by                 | tcs-sim, as it starts     | the kernel, by a    |
   |                         |                           | script in ``bin/``  |
   +-------------------------+---------------------------+---------------------+
   | Needs root              | No                        | Once, to make the   |
   |                         |                           | device              |
   +-------------------------+---------------------------+---------------------+
   | tcspecial reaches it    | over UDP, or a            | by opening it in    |
   |                         | pseudo-terminal           | ``/dev``, as the    |
   |                         |                           | hardware            |
   +-------------------------+---------------------------+---------------------+
   | Code it tests           | everything above the      | everything, down to |
   |                         | driver's transfers        | the kernel's system |
   |                         |                           | calls               |
   +-------------------------+---------------------------+---------------------+
   | tcs-sim sees            | every read and write      | writes, at its next |
   |                         |                           | step; never a read  |
   +-------------------------+---------------------------+---------------------+
   | Best for                | a laptop, a container, a  | the last test on a  |
   |                         | quick run                 | desk before the     |
   |                         |                           | hardware            |
   +-------------------------+---------------------------+---------------------+

So a dummy device is the better test, because the code that runs is the
code that flies, and a simulated device is the easier one to run.

There is a second reason both are kept. A dummy device needs an operating
system that makes one -- Linux's ``i2c-stub``, ``gpio-sim`` and the rest
-- and many operating systems have nothing like them. A simulated device
needs only a UDP socket or a pseudo-terminal, so it lets tcspecial be
developed and tested on an operating system with no dummy devices at all.

You choose in the **simulator file**, never in the configuration, so the
configuration you test is the one that flies, byte for byte. Each device
of a type with a choice says ``reach``, and may keep the settings of both
ways, so switching is changing one word:

.. code-block:: yaml

   # Not built yet: the design, for review.
   simulated_devices:
     - type i2c:
         - manufacturer ti:             # under its maker and part, as in
             - part ina226:             # the configuration
                 - device: eps_monitor
                   simulate: true
                   reach: dummy         # or: simulated
                   simulated:
                     sim_address: "127.0.0.4:5300"
                   dummy:
                     path: /dev/i2c-7

``reach`` takes:

``simulated``
    tcs-sim answers over UDP at ``sim_address``.
``pty``
    tcs-sim makes a pseudo-terminal and a link to it at ``path``: also a
    simulated device, for the types that carry bytes, such as ``spi``.
``dummy``
    tcspecial opens the kernel's dummy device at ``path``.

The types with a choice, and their ways:

.. list-table:: The ways each type of device may be reached
   :header-rows: 1
   :widths: 46 12 9 11

   * - Type
     - ``simulated``
     - ``pty``
     - ``dummy``
   * - ``i2c`` that reads registers, and ``i2c_tmass``
     - yes
     - --
     - yes
   * - ``gpio_in``, ``gpio_out``, ``gpio_inout``
     - yes
     - --
     - yes
   * - ``evdev``, such as a joystick (its dummy device is one tcs-sim
       makes as it starts, once tcs-helpers' ``bin/mkuinput`` has given you
       ``/dev/uinput``)
     - yes
     - --
     - yes
   * - ``phc``, a PTP hardware clock (its dummy device is a ``netdevsim``
       device's clock, from tcs-helpers' ``bin/mkphc``)
     - yes
     - --
     - yes
   * - ``v4l2``, a camera (its dummy device is a ``vivid`` camera, the
       kernel's video test driver's, from tcs-helpers' ``bin/mkv4l2``)
     - yes
     - --
     - yes
   * - ``usb``, a vendor-specific USB device (its dummy device is one
       tcs-sim plays on ``dummy_hcd``, the kernel's dummy USB host
       controller, once tcs-helpers' ``bin/mkusb`` lets it)
     - yes
     - --
     - yes
   * - ``iio``
     - yes
     - yes
     - yes
   * - ``spi``, ``spi_tmass``, ``rpmsg``
     - yes
     - yes
     - --
   * - ``audio``, ``rtc``, ``wifi`` (their dummy devices are the
       kernel's loopback sound card, its test clock and its simulated
       Wi-Fi radios)
     - yes
     - --
     - yes
   * - ``hdlc`` (there is no HDLC dummy device)
     - yes
     - --
     - --
   * - ``bluetooth`` (there is no dummy Bluetooth sensor yet)
     - yes
     - --
     - --

Every other type has one way, at the configuration's own endpoint, and
says no ``reach``. A ``network`` device, over UDP or TCP, needs no choice
at all: to tcspecial, the real device, a simulated one and a dummy one are
all a socket at an address, and only the software answering at the far
end differs. So a network device is the same test whatever answers it.

To move a device from a simulated device to a dummy device:

1. Make the dummy device, once per boot. For an I2C device at address
   ``0x40``:

   .. code-block:: console

      $ ../tcs-helpers/bin/mki2c --on-this-host 0x40

   It asks for your password, since loading the kernel's module needs
   root, and ends by printing the bus it made, such as ``path:
   /dev/i2c-7``. Give it every address the configuration's I2C devices
   use, in one run: the stub takes its addresses only as it is loaded.

2. Put that bus under the device's ``dummy:`` in the simulator file, as
   ``path``, and set ``reach: dummy``.

3. Check the pair:

   .. code-block:: console

      $ cargo run -q --bin tcs-verify -- mine.ytcs mine-sim.yaml

   It prints nothing when they agree. A ``reach`` with no settings for its
   way, or a way the type does not have, is named with what to write.

4. Run as before. tcspecial's start-up summary says what it reached, for
   example::

      eps_monitor: a dummy device: /dev/i2c-7 is the i2c-stub's adapter

   and with ``reach: simulated``::

      eps_monitor: a simulated device: 127.0.0.4:5300 is a loopback address

What goes wrong:

* **"no chip at 0x40"**: the stub was made without that address. Run
  tcs-helpers' ``bin/mki2c`` again with every address the configuration uses.
* **"/dev/i2c-7 is a real adapter"**: the number moved, which bus numbers
  do after a reboot or a new device. Run tcs-helpers' ``bin/mki2c`` again and
  use the bus it prints.
* **"reach is not stated"**: a device of a type with a choice gives none.
  There is no default: say which way.
* **"sim_address is no longer said in a configuration"**: an older
  configuration. Move the address to the device's ``simulated:`` in the
  simulator file, with ``reach: simulated``.

Under ``simulate: none``, the flight setting, ``reach`` is not read at all,
and every device is opened at the hardware its configuration names.

Waiting for the simulator
^^^^^^^^^^^^^^^^^^^^^^^^^
A simulated device has to exist before tcspecial looks for it, so in a run
with simulated devices tcs-sim is started first, and tcspecial only once
tcs-sim has said it has made them all. tcs-sim makes every simulated device as
it starts; a panel's button
decides only whether that device sends.

tcs-sim says whether it is ready at the UDP address its simulator file gives
in a ``tcs-sim`` section, which every simulator file needs:

.. code-block:: yaml

   tcs-sim:
     ready: "127.0.0.1:7903"

Use an address no other run uses: a tcs-sim left running holds it, and a second
one started on the same address is refused, naming it. tcs-sim does not start
under ``simulate: none``, there being nothing for it to do.

tcs-moc does the waiting itself. Under ``some`` or ``all`` it asks at that
address first; a simulator already running on the same configuration,
simulator file and mode is used and left running, one set up for anything
else is refused, saying what differs, and otherwise tcs-moc starts tcs-sim and
waits for it. The simulator file is compared as the configuration is, by a
digest of what it says rather than of its bytes: of its settings and of its
world, in one order, so that a comment or another order is the same file and
a figure changed in the model is not. Under ``none`` it
starts tcspecial alone. For a run started by hand, ``tcs-sim --wait`` is the
waiting:

.. code-block:: console

   $ tcs-sim x.ytcs &
   $ tcs-sim --wait x.ytcs && tcspecial x.ytcs

``--wait`` waits thirty seconds, or as many as ``--wait=<seconds>`` says, and
exits with a failure saying what it last heard: nothing, which is a tcs-sim not
running or an address that is wrong, or a simulator still starting, or one that
failed or is set up for another run. A simulator given several configurations
is waited for with the same files, in the same order, and the same
``--simulator``: what it is set up for is a digest of them in that order. A
ground station of its own waits through ``tcsmoc::simulator::wait``, or
``tcsmoc.simulator.wait`` in Python.

Each device starts silent, until its panel's button is pressed, unless the
simulator file says ``enable: true`` of it or of its group, and then it starts
sending as though the button had been pressed. ``tcs-sim --sending`` starts
every one sending, for a test with nobody at the window: the F´ bridge's is
one (see `The F´ bridge`_).

Every simulated device at once
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
``make simulated-devices-test`` runs tcspecial against tcs-sim with a device
of each type tcs-sim simulates, and checks that each one's data reaches the
ground:

.. code-block:: console

   $ make simulated-devices-test
   ...
     ok   text: 50 datagrams, 800 bytes, part of tcs-sim's text
     ok   line: 50 datagrams, 800 bytes
     ok   bus: 50 datagrams, 800 bytes
     ...
     left out can: no virtual CAN bus is up; make mkvcan makes one, as root

It writes its configuration into ``tests/simulated-devices/run``, where the
simulated devices' paths are: a device file, a serial line, a serial line that
is an RS-485 bus, a SPI peripheral, an rpmsg channel and an IIO buffer, each a
file or pseudo-terminal tcs-sim makes, and an HDLC line reached at its
``sim_address``. A CAN device is added where a virtual CAN bus is up, and a
GPIO device where a ``gpio-sim`` chip is there for the user running it; the
test makes neither, since both need root, and says which it left out. It starts
tcs-sim with ``--sending``, waits for it, starts tcspecial, connects as a ground
station does, and listens for ten seconds. Then it stops tcs-sim with a signal,
as a harness does, and checks that every simulated device is gone. tcs-sim's
window opens for the length of the test, so a display is needed.

Its ports are 47000 to 47999, and it holds ``tcs-ports.lock``, beside the
main checkout (``TCS_PORTS_LOCK``, from ``beside.mk``), while it runs, so that it never runs at the same time as another
test that starts tcspecial and tcs-sim and holds the same lock.

Building tcspecial for a vehicle
--------------------------------

A tcspecial contains the device types it was built with, and no others.
Each type is a Cargo feature named as a configuration writes the type --
``device-file``, ``serial``, ``i2c``, ``spi``, ``i2c_tmass``, ``spi_tmass``,
``can``, ``iio``, ``rpmsg``, ``gpio_in``, ``gpio_out``, ``gpio_inout`` and
``hdlc``, and ``raw`` for raw network sockets, a sensor's feature bringing its
bus's with it -- and a build
with the defaults has all of them, which is what ``cargo build --workspace``
and the tests make. A build for a vehicle names the types it flies:

.. code-block:: console

   $ cargo build -p tcspecial --release --no-default-features \
       --features serial,i2c

Build it with ``-p tcspecial`` and nothing else beside it: Cargo turns on,
for everything built in one command, every feature anything in that command
asks for.

The network type over UDP, TCP and Unix-domain sockets is in every build,
because the link to the ground is UDP, and so is every node that reaches no
interface: computations, logs, tees, null nodes, the ping node and the app
nodes. ``i2c``, ``spi``, their sensors, ``can``, ``iio``, ``rpmsg``, the
three kinds of discrete lines and ``hdlc`` are Linux interfaces, and asking for one when building for another operating
system stops the build, saying which.

A build says what it contains:

.. code-block:: console

   $ tcspecial --types
   serial,i2c

and says it again as it starts, as ``device types built:``. A configuration
with a node of a type the build lacks is refused before anything is opened:

.. code-block:: console

   "heaters_1" is a gpio node, and the tcspecial it is for is built without
   gpio: build tcspecial with --features gpio, or take the node out of the
   configuration

``tcs-verify --types=`` asks the same question on the ground, without the
vehicle; see the `tcs-verify manual <tcs-verify.html>`__.

Watching tcspecial work
-----------------------

A tcspecial built with the ``visual`` feature can show what it is doing. Never
build a tcspecial that flies this way: the feature is for a vehicle on a desk,
and the window toolkit it brings in, Slint, is licensed to TCS for desktop
programs, not for embedded systems.

.. code-block:: console

   $ cargo build -p tcspecial --features visual
   $ target/debug/tcspecial --visual examples/simple-app/simple-app.ytcs

The window draws the configuration as tcs-cfge does -- the three working panes,
every node where the editor puts it, every link along its route, and the
simulator file's physical model in the Physical pane to their left, the
simulator file being the one tcs-sim would read for the configuration,
``DEVICE_SIM_YAML`` or the one beside it, read for the drawing and nothing else
-- and lights a link each time data is sent over it: a wide line, a shade
lighter than the link's own colour, appears under it and goes a quarter of a
second later. A link carrying a reading every second blinks once a second.

A configuration that includes other files opens a window for each of them as
well, at any depth, drawn as tcs-cfge draws that subdiagram's page, with its
edge in the margins and its own physical model; on the page of the file that
includes it, each is a box, and a node inside it, however deep, is drawn at
the box. A link blinks on every page it is drawn on.

Nothing in the windows can be pressed. Close any of them to stop tcspecial,
which stops as it does on an interrupt; if tcspecial stops first, the windows
close.

The window is for a run with simulated or dummy devices, so ``--visual`` wants
a simulator file stating ``simulate: some`` or ``simulate: all`` -- the
example's states ``all``. Under ``simulate: none``, which is the flight
setting and what a run without a simulator file gets, it is refused before
anything is opened: a window there would be a window opened in flight.

A tcspecial built without the feature refuses ``--visual``, saying how to
build one that has it.

A lossy link to the ground
--------------------------

The ground can lose packets on its link to the vehicle, to test a ground
station or a vehicle against a link that drops them. tcspecial does not: no
build of it holds anything that loses a packet, so none can fly. The rate is
in the run's simulator file, beside its other settings, in a section of its
own:

.. code-block:: yaml

   gateway:
     bit_error_rate: 1e-5
     seed: 42

tcs-moc and lander-station lose packets in their own links. A ground
through Yamcs -- ``thermostat_yamcs.py``, ``ping_yamcs.py``,
``lander_yamcs.py`` -- starts ``tcs-relay`` between Yamcs and the vehicle,
which loses them there, and holds them for the lander's delay as well:

.. code-block:: console

   $ DEVICE_SIM_YAML=lossy-sim.yaml target/debug/tcs-moc \
       examples/thermostat/thermostat.ytcs

``bit_error_rate`` is flips per bit, from 0 to 1. Each packet up or down -- a
command, an answer, a beacon, the gateway's data either way -- is lost whole
with the chance that at least one of its bits flips, ``1 - (1 - p)^bits``: at
``1e-5``, a 100-byte packet is lost about one time in 125. ``seed`` is where
the random numbers start:

* left out, or blank: the default, 1, so that every run loses the same
  packets;
* a whole number: that number, to have again the losses of a run that used
  it;
* ``random``: one drawn from the clock, for losses no run has had before.

The ground says the seed and which of the three it was as it starts, so that
a run with a random seed can be had again by stating the seed it drew.

It is simulation, so the ground refuses it under ``simulate: none``, the
flight setting, as it refuses the lander's delay: a ground that lost packets
in a flight would be as wrong as a vehicle that did.

Test code and the flight check
------------------------------

``--visual`` is *test code*: there for testing, and
never to fly. tcspecial checks for test code before it sends its first beacon,
and every beacon then says what it found, in the field after the restart
flag:

* ``flight``: the run is under ``simulate: none`` and the build has no
  feature that never flies.
* ``test``: anything else -- a run under ``simulate: some`` or ``all``, or a
  build with the ``visual`` feature, whether or not it is asked for.

It is in every beacon, not said once, because any packet can be lost.

After starting tcspecial for a flight, wait long enough for it to start, then
check the flight check of a beacon heard since: it must say ``flight``. tcs-moc
run under ``simulate: none`` does this for you: a beacon saying ``test``
puts ``TEST CODE`` first on its beacon line and asks whether to go on. A
station that has heard no beacon has not heard the check.

Running tcspecial under a supervisor
------------------------------------

tcspecial is two processes. The one that is started is tcspecial's own
supervisor: it starts a second, its *child*, to run the vehicle, waits for
it, and starts a fresh one when it ends -- on the configuration a RESTART
named, or, when the child failed, on the configuration beneath the one that
failed (see `Configurations kept on board`_). It passes SIGINT and SIGTERM
on to the child, and a child whose supervisor has gone ends too. ``ps``
shows both, the child the supervisor's. The supervisor exits 0 when its
child was told to stop and stopped, and 1 when it gives up: the command
line's configuration refused before anything was opened, which would be
refused again at every start, or, in a simulated run, any failure of it.
In flight, a command line's configuration that fails as it opens is
started again, after a delay that doubles from a second to a minute.

Something must still start the supervisor again if it ends: a power cycle
and a machine that hangs end it too. The ``tcspecial`` package's systemd
unit does that. It runs
``/opt/tcs/bin/tcspecial /etc/opt/tcs/tcspecial/tcspecial.ytcs`` in
``/var/opt/tcs/tcspecial``, with no simulator file and so the flight
setting, and starts it again a second after it exits, however often it
does. It is installed and not enabled, and does nothing until a
configuration is at that path: no package ships one, because a vehicle that
flew an example in place of its own would be flying the wrong devices.
So, as root:

.. code-block:: console

   # cp vehicle.ytcs /etc/opt/tcs/tcspecial/tcspecial.ytcs
   # tcs-verify --types=$(tcspecial --types) /etc/opt/tcs/tcspecial/tcspecial.ytcs
   # systemctl enable --now tcspecial

The configuration's ``state_file`` and ``log.directory`` belong under
``/var/opt/tcs/tcspecial``, on storage that survives a power cycle. tcspecial
keeps two locks beside the state file: its name with ``.lock`` added,
which the supervisor holds for as long as it runs, so that a second
tcspecial given the same state file is refused, naming it; and its name
with ``.update`` added, which anything changing the state file takes while
it does (see `Configurations kept on board`_). Each device its nodes open
is locked too, and a second tcspecial given the same device is refused,
naming it. To run two on one machine,
give each its own ``state_file``, ``log.directory``, addresses and devices. An XML
configuration is named with ``systemctl edit tcspecial``, in a drop-in
that sets ``ExecStart`` and ``ConditionPathExists`` to the ``.xtcs`` file.

Testing
=======
Testing is done with two programs, and a third that checks the files they
read, each with a manual of its own:

* tcs-moc - Simulates an operations center/mission control application. It
  communicates to TCSpecial via UDP datagrams: see the `tcs-moc manual
  <tcs-moc.html>`__.

* tcs-sim - Simulates devices using various types of communication protocols
  and errors: see the `tcs-sim manual <tcs-sim.html>`__.

* tcs-verify - Checks a configuration and prints what is wrong with it, without
  running any of it: see the `tcs-verify manual <tcs-verify.html>`__.

Configuration File Formats
==========================
A configuration file may be written in YAML or XML. Both describe the same
settings and are read into the same values, so the choice is one of local
preference and tooling rather than of capability.

The two spellings have names of their own, as XTCE is the name of XML held
to one schema:

**XTCS**
    A configuration written in XML and held to ``tcspecial.xsd``.

**YTCS**
    The same configuration written in YAML and held to
    ``tcspecial.schema.json``, a JSON Schema.

Both schemas are in ``tcsprotocol/schema``, installed under
``share/tcspecial/schema``, beside the pair for the simulator's own file.
They check a file's shape -- which sections there are and which words are
words -- and not whether it can be flown, which is tcs-verify's to say: a file
a schema accepts may still be refused. tcs-cfge writes either spelling, and
writes into each file a reference to its schema, so that another editor can
check it.

The format is taken from the file's extension, which is a configuration's
own rather than its language's:

.. code-block:: text

   .ytcs           YTCS, YAML
   .xtcs           XTCS, XML
   anything else   refused

A file whose extension is neither is refused, naming the file and what a
configuration file is called. Configurations were once named ``.yaml``,
``.yml`` or ``.xml``; one still named so is refused with the name to give it,
``vehicle.yaml`` being told to become ``vehicle.ytcs``. A device simulator
file is not a tcspecial configuration and keeps its language's extension,
``.yaml``.

JSON was read as well, and was what a file with no extension or an
unfamiliar one was assumed to be, which made a misspelled extension not an
error but a file parsed as the wrong language. Nothing was written in it
that was not also written in YAML.

Character encodings
-------------------
Every YAML and XML file a TCS program reads -- a configuration in either
spelling, a simulator file, a node description tcs-cfge reads -- may be
written in any of the encodings its language requires a reader to take.
Most editors write UTF-8, and nothing needs doing; this is for a file
written by a tool that writes UTF-16, as some Windows programs do.

.. list-table:: The encodings each language's files may be in
   :header-rows: 1
   :widths: 14 30 56

   * - Language
     - Encodings
     - How the encoding is found
   * - YAML
     - UTF-8, UTF-16 and UTF-32, each in either byte order, with or
       without a byte order mark
     - From the first bytes, as YAML 1.2's section 5.2 says: a byte order
       mark where there is one, and otherwise the zero bytes around the
       first character, which must then be ASCII. A file that begins
       neither way is UTF-8.
   * - XML
     - UTF-8, with or without a byte order mark, and UTF-16
     - From the byte order mark, or the bytes of the declaration's ``<?``,
       as XML 1.0's Appendix F says; and the XML declaration's
       ``encoding`` must agree with what the bytes are.

UTF-16 in XML is written in one of two ways:

1. With a byte order mark, and the declaration saying
   ``encoding="UTF-16"`` or naming no encoding at all. This is what XML
   expects of UTF-16, and what most tools write.
2. With no byte order mark, and the declaration naming the byte order:
   ``encoding="UTF-16LE"`` for the low byte first, ``encoding="UTF-16BE"``
   for the high byte first.

``encoding`` is matched without regard to case, so ``utf-8`` is UTF-8.

What is refused, and why, is given at the line and column it was found,
counted in characters, after the file's name:

.. list-table:: What is refused, and what to do
   :header-rows: 1
   :widths: 40 60

   * - Refused
     - What to do
   * - Bytes that are no character in the encoding found: a byte no UTF-8
       character begins with, half of a UTF-16 surrogate pair alone, a
       UTF-32 value past the last character
     - Look at the line and column given. A file saved as Latin-1 or
       Windows-1252, say, holds bytes that are no UTF-8; save it again as
       UTF-8.
   * - A UTF-16 file with an odd number of bytes, or a UTF-32 one whose
       length is no multiple of four
     - The file was probably cut short, in copying or writing; make it
       again.
   * - An XML declaration naming any other encoding, ``ISO-8859-1`` say
     - Save the file as UTF-8, or as UTF-16 with a byte order mark, and
       declare that encoding.
   * - An XML declaration naming another encoding than the bytes are in
     - Make the declaration name the encoding the file is in, or save the
       file in the one it names.
   * - XML in UTF-16 with a byte order mark, declared ``UTF-16LE`` or
       ``UTF-16BE``, names that mean the file has no mark
     - Declare ``encoding="UTF-16"``, or save the file without the mark.
   * - XML in UTF-16 with no byte order mark, declared ``UTF-16`` or with
       no declaration
     - Declare the byte order, as the message says, or save the file with
       a byte order mark.
   * - XML in UTF-32
     - Save the file as UTF-8, or as UTF-16 with a byte order mark. XML
       does not require a reader to take UTF-32, so TCS does not.

A file is written back in the encoding it was read in: tcs-cfge saves an
edited file, and ``tcs-verify --set-interface`` sets a configuration's
interface, in the encoding and with the byte order mark it had. A file
either of them begins, or a copy Save as writes in the other spelling, is
UTF-8 with no mark.

(The links carry packets stated in XTCE: the fixed commands in
``tcsprotocol/xtce/fixed.xtce`` and ``tcsprotocol/xtce/fixed-queries.xtce``,
the beacon in ``tcsprotocol/xtce/beacon.xtce`` and the rest in
``tcsprotocol/xtce/link.xtce``. Those are not configuration files and are
unaffected; a configuration names the last, as its ``interface``: see `Which
interface it is written for`_.)

TCS Files
=========
Two configuration files, and neither of them has a name of its own. Any name
will do so long as it ends in ``.ytcs`` or ``.xtcs``, which is what says how to
read it; the names used throughout this manual are the shipped examples' and
are suggestions, nothing more.

the configuration
    Everything tcspecial is configured with. Its ``tcspecial`` section is the
    command interpreter's own settings -- the ports it takes commands on, where
    beacons go and how often, and where the telemetry log goes -- and its
    ``gateways``, ``vehicle`` and ``devices`` sections say which nodes there
    are, what each of them does and how the lines between them run. Named on the
    command line of every program that reads it, which is tcspecial, tcs-moc,
    tcs-sim and tcs-verify.

the simulator configuration file
    How a simulated device behaves: how often it produces a packet, how it
    divides one into segments, and what in the physical model it is joined
    to if it is. Read only by tcs-sim, which takes it from ``DEVICE_SIM_YAML``, and by
    tcs-moc, which shows it and acts on none of it. There is nothing in it
    about the devices themselves.

A configuration may be written as several files. The one named on the command
line is the top file, and its ``include`` list names the others, each read in
the top file's spelling and taken in as if it were written there. Each is a
subdiagram, with a name of its own and its file's path under it, and an
included file may have an ``include`` list of its own, so subdiagrams nest:

.. code-block:: yaml

   include:
     - subdiagram: thermostat-common
       path: ../thermostat-common/thermostat

In XML it is one element with the two as attributes, ``<include
name="thermostat-common" path="../thermostat-common/thermostat"/>``. The name
is the subdiagram's, the name tcs-cfge draws its box under, and is no node's
and no other subdiagram's in any file, with no dot or slash in it. An include written as a
bare path, as includes once were, is refused, saying how to write it now.

An include's path is relative to the directory of the file that writes it: it
is the file's path from there, without the extension, ``zone`` for
``zone.ytcs`` beside that file and ``../thermostat-common/thermostat`` for
``thermostat.ytcs`` in a directory beside its own. Nothing in it is expanded, so an include that is
absolute, that begins with ``~`` or that has a ``$`` in it is refused, saying
so, rather than looked for as a file of that name; so is an empty one, and one
with a part that is empty or ``.``. An included file has no ``tcspecial``
section, no file is read twice, which also refuses an include that comes back
round to a file that includes it, and no two files have a node of one name, since a node is known by its name in every file:
a line in one file may run to a node in another. Only to one the other file
exports, though. An included file's ``exports`` section says, for each of
the four terminals, which nodes inside it a line from outside may reach
there, and a line that crosses into or out of the file anywhere else is
refused, saying which list to add the node to. A line crossing several
subdiagrams' edges must be exported at each: a file may name a node of a
subdiagram inside it, passing it outwards:

.. code-block:: yaml

   exports:
     world-out: [consensus_temp, gpio-out-tmass1, gpio-out-tmass2, to_k1, to_k2, to_k3]

In XML each name is an element of its own, ``<world-out>to_k1</world-out>``,
inside ``<exports>``. A top file has nothing around it and may not have the
section. tcs-cfge draws an included file as a box whose corner terminals are
its exports, and writes the section back as it read it. The digest takes in each
include, name and path, as it is written, and which subdiagram wrote it, so a set of files digests alike from
wherever it is read. Two examples that fly one vehicle include it from a directory of their
own: see `The thermostat-yamcs example`_.

tcspecial once read a configuration of its own as well, named by
``TCSPECIAL_CONFIG_PATH``, which said where commands are taken, where beacons
go and where the log is written. Every configuration must state those in its ``tcspecial`` section, so
there is nothing left for a second file to answer and no second file to
disagree with the one being flown.

The Device Configuration
=========================
The devices are a section of the tcspecial configuration file: a
description, the ``tcspecial`` section, an optional section of groups, and the
data handlers themselves. A group is a rate and nothing else: the devices in
it are read together, every ``polling_interval`` of the group, and each device states
the rest of what it is for itself.

.. code-block:: text

   description    free text

   tcspecial                       optional
     ...          the command interpreter's own settings, of which
                  beacon.send and beacon.recv are read

   device_groups                  optional
     name         the name devices refer to
     interval     how often the group is read, as a length of time

   devices
     type <type>  one for each type of device there is, holding its
                  devices
       device    the handler's name, which commands address it by and the
                  panels show
       group      the group it is read with, if any
       ...        any of the attributes below

The shipped examples each carry a ``tcspecial`` section, first in the file, so
one file says what the set is and where its command interpreter belongs.
``beacon.send`` and ``beacon.recv`` are read from it, since where a set's
beacons go is the set's own business; the rest is not read yet, tcspecial being placed by the
file ``TCSPECIAL_CONFIG_PATH`` names. It is all checked when the file is
loaded -- a section that could never place a command interpreter is refused
where it is read.

What follows is the attributes every device has, whatever it is, and then one
section per type of device for the attributes only that type has. A device's
type is the ``type`` it is written under -- ``- type i2c:`` in YAML, ``<type
name="i2c">`` in XML -- and the device is then held to that type's attributes
and no others: a device file stating a ``protocol``, or a network device
stating a ``path``, is refused.

A device of any type but ``network``, ``device-file`` and the programs,
``app_dev`` and ``app_all_dev``, is a particular part, so its
node is written under its maker and then its part number, between the type
and the node:

.. code-block:: yaml

   devices:
     - type i2c:
         - manufacturer ti:
             - part tmp101:
                 - device: temp_1
                   address: "0x48"
                   path: /dev/i2c-1

and in XML ``<manufacturer name="ti">`` holding ``<part name="tmp101">``
holding the node. To write one:

1. Find the maker's short name and the part number on the part's datasheet,
   and write both in lower case, as ``ti`` and ``tmp101``. The ones TCS knows
   are listed in ``tcsprotocol/src/node/chip/mod.rs``.
2. Where the maker is not known, write ``- manufacturer unknown:``. Where the
   part number is not known, write ``- part unk-`` and a number: one more
   than the highest ``unk-`` number the configuration and its included files
   already have, starting at ``unk-1``. Each such number stands for one part.
3. Write the devices that are the same part under one ``- part`` entry.
4. Where TCS knows no datasheet for the part -- every ``unk-`` part, and a
   few it knows -- you may give the part's, as the first entry under its
   ``- part``, which tcs-cfge's Datasheet button then opens:

   .. code-block:: yaml

      - manufacturer unknown:
          - part unk-1:
              - datasheet: "https://example.com/our-sensor.pdf"
              - device: temp_1

   In XML it is the part's attribute, ``<part name="unk-1"
   datasheet="https://example.com/our-sensor.pdf">``. Write the whole
   address, starting ``https://``. A datasheet for a part TCS already knows
   one for is refused, and says where TCS's is.
5. In the simulator file, write each simulated device under the same maker
   and part as its node: the two files must agree. The simulator file gives
   no datasheet.
6. Check the pair with ``tcs-verify``. It prints nothing when they agree.

A part TCS knows is checked: a part under another maker, a part of a type it
cannot be -- an INA226 under ``spi`` -- and an I2C device at an address its
part cannot answer at are each refused, saying what to write. A part TCS
does not know, an ``unknown`` maker and an ``unk-`` part are taken as
written and checked against nothing; ``tcs-verify --summary`` lists every
device's part, and says which are not checked. A device written straight
under its type, as configurations were before 2026-11, is refused, and
``tools/convert-format.py`` rewrites such a file, putting each device under
``unknown`` and a part number of its own: name a configuration's files and
its simulator file in one run, so that the two are given the same numbers.

Supported and experimental interfaces
-------------------------------------
Ten types of device are supported: ``network``, ``device-file``,
``serial``, ``i2c``, ``spi``, ``can``, ``iio``, and the three kinds of
discrete lines, ``gpio_in``, ``gpio_out`` and ``gpio_inout``.

CAN, IIO and the discrete lines were experimental until each was flown
against the kernel's dummy device for it, which is what supported means for
them: tcspecial's node code is run against a CAN bus of the kernel's
``vcan``, a sensor of its ``iio_dummy`` and a chip of its ``gpio-sim``, the
far end of each played through the kernel and not by tcs-sim, by
``tcspecial/tests/kernel-dummies.rs``. Each test checks that the device's
data reaches the ground and, where the type has an output, that the ground's
commands reach the device. Each type has an example that the test flies, in
``examples/can``, ``examples/iio`` and ``examples/gpio``. The IIO test needs
a kernel whose ``iio_dummy`` has the buffer tcspecial reads, which a stock
distribution kernel such as Ubuntu's lacks and the one the tests build has
(see `An IIO Device`_).
The devices need root to make, so a plain ``cargo test`` leaves these tests
out, and ``make kernel-dummies-test`` runs them in a virtual machine: see
`Making the Kernel's Dummy Devices`_. A test whose device is not there fails,
saying which device and what makes it. What a dummy device cannot show is a
real controller, chip or sensor: a bus's bitrate and errors, a line's
electrical behaviour, a driver's own channels.

Some of what follows is still marked **experimental, not yet supported**:
RS-485 on a serial line, and the ``rpmsg``, ``hdlc``, ``evdev``, ``phc``,
``v4l2``, ``usb`` and ``bluetooth`` types of device.
Each is written, parses, reaches a handler and has tests of its rules; none
has been run against the hardware it describes or a dummy device the kernel
makes. They stay experimental because the kernel has no dummy device for
them, so there is nothing to fly them against
short of the hardware: an rpmsg channel needs a remote processor and its
firmware, a synchronous HDLC line needs a card, and RS-485's direction
control is the driver of a real UART, which a pseudo-terminal refuses.

``evdev`` is the exception: it is flown against an event device made through
the kernel's ``uinput`` by ``tcspecial/tests/kernel-dummies.rs``, as the
supported types are against theirs, and tcs-sim makes its dummy device,
but it has no example of its own yet (see `An Evdev Device`_). So is
``phc``, flown against a ``netdevsim`` device's clock, ``v4l2``, flown
against a ``vivid`` camera, and ``usb``, flown against a device played on
``dummy_hcd``, with no example of their own either (see `A Phc Device`_,
`A V4l2 Device`_ and `A Usb Device`_). ``bluetooth`` has no dummy device:
it is flown at a ``sim_address``, and its protocol against a sensor
played over a socket pair, but no radio has carried it (see `A Bluetooth
Device`_).

Read them as a statement of what the configuration will be rather than as a
feature to rely on. They may change in ways the supported types will not.

Attributes Every Device Has
----------------------------
.. list-table:: The attributes every device has
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``device``
     - the handler's name, which commands address it by and the panels show:
       device: temp_1 in YAML, <device name="temp_1"> in XML
   * - ``group``
     - the group it is read with, if any. Optional: a device in no group states
       its own rate, or is read as it sends -- see `How a Device's Data Is
       Read`_
   * - ``type``
     - not an attribute but the type it is written under, as - type network: or
       <type name="network">, one of network | device-file | serial | i2c | spi
       | can | iio | gpio_in | gpio_out | gpio_inout, or one of the
       experimental rpmsg | hdlc | evdev | phc | v4l2 | usb | bluetooth

How a device is driven
^^^^^^^^^^^^^^^^^^^^^^^

**One attribute says it.** A device that states a ``trigger`` is asked, and
one that states none is read; nothing else decides it, and nothing decides it
for a file that leaves it out.

.. list-table:: What asks a device to answer
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``trigger``
     - what to send to make it answer, as one or more parts: text as a quoted C
       string, bytes in hexadecimal in square brackets. The device is asked, as
       often as its group is read or as its polling_interval says

A device with a ``trigger`` is asked, so the trigger is the question and the
group, or the device's own ``polling_interval``, is the clock.

A device with no ``trigger`` sends on its own, or holds a value to be read,
so there is nothing to send it. A simulated one that sends is driven at the
rate its simulator configuration gives it, which is how fast tcs-sim
produces data rather than how fast the device would.

A device's name -- ``device: temp_1`` -- belongs to a handler and never to a
group: it is what tells one handler of a group from another, and what every
command about a handler names it by. There is no number beside it -- a handler
used to state a ``dh_id`` as well, which was a second identity for one device
to keep consistent by hand. An OC address and an OC port are given together or
not at all, and a handler needs them before it can be started.

The two types of device
------------------------
A device either sends of its own accord or answers a request, and which it is
decides where its timing is written down.

**periodic** -- the device sends and tcspecial reads. It states no
``trigger`` and no interval of its own. Nothing here says when it sends: how
fast a simulated one produces data is a property of the simulation, so that
figure is in the simulator configuration.

**triggered** -- tcspecial sends a request and the device answers. It states
the ``trigger`` to send, because tcspecial does the sending and what to send
comes from the device's interface document, and how often the trigger goes
out is the ``polling_interval`` of the device group it is in, or, in no
group, its own. Its entry in the simulator configuration states no
interval at all, packet or segment: such a device sends when it is asked, so
a rate there would govern nothing.

So each type states its timing in one place and the other type's place is
empty, which is what lets a file be read without deciding anything: the rate a
device is asked at is in the tcspecial configuration, and the rate a device
sends at is the simulator configuration's ``packet_interval``. Every one of
them is a length of time, as `Lengths of Time`_ says.

In a graph, a ``trigger`` is also what allows anything to be sent to a device
at all. What is written to a device that is read is the question it answers,
and the trigger is the bytes of that question -- so a device that states none
is one the configuration describes as only read, and a link delivering into it
is refused, naming both ends. The usual cause is a link drawn to the wrong
node, which nothing else in a configuration would reveal. A device that is
written and never read is a different thing and takes no trigger: a heater, a
valve or a latch is driven rather than asked, and a trigger on one would be
bytes written before a read that never happens.

**The trigger itself** is bytes, not text, since an interface document asks
for what it asks for. It is written as one or more **parts**, one after
another, each in one of two notations, and the trigger is the bytes the parts
make together.

**Bytes** are written in hexadecimal inside square brackets, each one or two
digits in either case, with a space between one byte and the next -- ``5``
and ``05`` are the same byte::

   trigger: '[55]'
   trigger: '[55 AA 0D]'
   trigger: '[d]'

There is no ``x`` inside the brackets, ``0x`` included: everything between
them is hexadecimal, so a prefix saying so would be saying it for a notation
that has no alternative. A run of digits is not split into bytes -- ``[55AA]``
is refused rather than read as two, so that how many bytes a value means
never depends on counting its digits.

**Text** is written as a string in C's notation, **quotes and all**, which is
what its escapes need -- ``\\`` ``\"`` ``\'`` ``\n`` ``\r`` ``\t`` ``\0``
``\a`` ``\b`` ``\f`` ``\v`` and ``\xNN``::

   trigger: '"READ\r"'
   trigger: '"\x02ARM\x03"'

And the two together, with a space between parts or none::

   trigger: '"AT" [0D 0A]'
   trigger: '[02] "ARM" [03]'

Which notation a part is in follows from its first character and nothing
else: a quote opens text and a bracket opens bytes. ``52`` is a plausible byte
and a plausible pair of digits, so something has to say which, and the mark is
it. A trigger written bare, as ``55`` or ``0x55`` -- which is how a single byte
was written once -- is refused, and told the brackets it wants: ``[55]``.

The marks are therefore part of the **value** rather than part of the way the
file is written, which is why a YAML trigger is written inside the format's
own quotes -- ``'"READ\r"'``, ``'[55]'`` -- and an XML one as
``<trigger>&quot;READ\r&quot;</trigger>`` or ``<trigger>[55]</trigger>``.

An escape C does not have is refused rather than passed through, a quote or a
bracket that opens and does not close is refused, and a trigger of no bytes at
all is refused: a device that answers requests has to be asked something.
Writing the escapes yourself is also how an XML configuration states a
trigger that a YAML one states with the format's own escapes.

What a device starts in
^^^^^^^^^^^^^^^^^^^^^^^^

.. list-table:: What a device starts in
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``init``
     - what to write to the device as the vehicle opens it, in the notation a
       trigger is written in. Optional

An actuator is in whatever state its hardware came up in
until the vehicle first decides something about it, which may be a while: a
thermostat decides when its group has been read, and a heater circuit that
came up on is warming the zone until then. ``init`` is what it is set to
instead, written as the node is opened -- as the vehicle starts, and again
whenever the ground starts the node after stopping it:

.. code-block:: yaml

   - type gpio_out:
       - manufacturer unknown:
           - part unk-1:
               - device: heaters_1
                 path: /dev/gpiochip0
                 lines: "4"
                 init: '"0"'

It is not only for what is driven. A sensor whose register has to be set
before it reads sensibly states that register's write here, and is then read
as any other:

.. code-block:: yaml

   - type i2c:
       - manufacturer unknown:
           - part unk-2:
               - device: temp_1
                 path: /dev/i2c-1
                 address: "0x48"
                 init: '"\x01\x60"'

A write that fails is a node that did not open: the vehicle does not start,
or a ``START_NODE`` is answered with the failure, saying which node and that
the init would not go. A device whose starting state nobody knows is the
thing ``init`` exists to prevent, so it is not flown without one.

``init`` is refused where nothing can be written as the node opens: lines that
are watched rather than driven, a sensor's sample buffer (``iio``), a link to
the ground, and a ``udp`` or ``unix_dgram`` device that is read and has no
``trigger``. That last is the device that speaks first: the vehicle learns
where it is from what arrives, and as the node opens nothing has. Give it a
trigger and it is reached at its address, init and all.

tcs-sim takes an init as something received. A simulated device that is asked
answers it as it would any request, which a real part would not: the vehicle
then reads one reading more than it asked for, on the pass after the node
opened.

How a Device's Data Is Read
----------------------------

This is how a configuration -- a graph of nodes -- gets data out of its
devices. Three things decide it: whether the device sends on its own or has
to be asked, whether it is in a device group, and, for one that is asked, how
long it takes to answer.

**Three ways data arrives.**

*Asked.* The device answers when it is sent something. The configuration
states that something as the device's ``trigger``, and tcspecial sends it.
A sensor behind a command protocol -- ``READ\r`` on a serial line, a register
number on an I\ :superscript:`2`\ C bus -- is asked.

*Read without asking.* The device produces data by itself: datagrams on a
socket, bytes on a serial line, frames on a CAN bus, samples in an IIO buffer,
edges on a GPIO line. It states no trigger, and tcspecial takes what has
arrived. On I\ :superscript:`2`\ C and SPI, where nothing moves unless the bus
is clocked, a read is itself the bus transaction, so a device there with no
trigger is read rather than asked.

Two types cannot be asked at all, and a ``trigger`` on one of them is refused
with the configuration: a set of discrete lines is read or driven and not
both, and an IIO device's sample buffer is read and never written -- what such
a device is configured with is in sysfs, not in the character device. Refused
on the ground rather than at the first read, because a vehicle that came up
and asked a question it cannot ask would have a sensor reporting nothing and
nothing saying why.

A ``read_size`` larger than one read of the interface carries is refused the
same way, naming both numbers. A CAN frame carries eight bytes, or sixty-four
on an FD bus, and an rpmsg message carries what the channel's
``max_message_bytes`` says -- 496 unless the file says otherwise. The rest is
refused rather than split over two frames: a reading assembled out of two
frames half arrives when one of them is lost, and nothing in the file says how
to put the halves back together.

*A program.* An ``app_dev`` is a program that writes its readings when it
chooses and is never asked; an ``app_all_dev`` answers whatever arrives on its
gateway interface, so the data that arrives is the question. Neither states a
trigger.

**When tcspecial reads.** The main loop works in passes.

* A device **in a group** is read when the group is due, every
  ``polling_interval`` of the group, and every device in the group is read in the same pass, one
  after another, so readings that will be compared are taken as close
  together as the hardware allows. Every group is due as the vehicle starts.
  The next time is counted from when the group was due, not from when the
  reads finished, so a group does not drift.
* A device **in no group** states how often itself, as ``polling_interval``:
  the time from the start of one read to the start of the next, counted from
  when the read was due as a group's is, so it does not drift.

  * On a part that originates nothing -- I\ :superscript:`2`\ C, SPI, a
    device file -- it times the read and, where the part is asked, the whole
    exchange: ask, wait any ``read_delay``, read.
  * On a part that sends -- a socket, a line, a bus of peers -- and is asked,
    it times the trigger alone. Its answers are read as they arrive.
  * A part that sends and is not asked is read as its data arrives, and a
    ``polling_interval`` on one is refused: nothing aboard decides when its
    data exists.

* Between passes tcspecial sleeps. It wakes when a group or a device is due,
  when a device that sends has sent something, and when the ground commands
  it. Nothing is looked at in between, so a vehicle whose devices are quiet
  uses no processor time, and what a device sends is read as it arrives.
* A pass reads one datum, at most, from each device that has sent something,
  after the groups that are due. A device that sends without stopping
  therefore holds up no other device, and no group.
* A read never waits. tcspecial asks whether there is anything to read first,
  and a device with nothing is a read of no bytes -- no reading, and nothing
  delivered.

**What a trigger does.** A device that states a ``trigger`` is sent it every
time it is read, in one of two orders:

* **No** ``read_delay``: read, then ask. A pass takes whatever the last ask
  produced and sends the trigger again, so each reading answers the
  *previous* pass's question. The first pass reads before anything has been
  asked.
* **With** ``read_delay``: ask, wait, then read. A pass sends the trigger,
  waits the delay -- what the part takes to answer, such as a conversion time
  -- and reads the answer to the question it just asked. The whole pass waits
  with it, so keep the delay as short as the part allows.

**The attributes.**

.. list-table:: What decides when a device is read
   :header-rows: 1
   :widths: 20 45 35

   * - Attribute
     - Means
     - Allowed
   * - ``group``
     - Read when the group is due, every ``polling_interval`` of the group
     - Any device except a program
   * - ``trigger``
     - The bytes that ask the device to answer
     - A device that is read, other than GPIO and a program
   * - ``read_delay``
     - How long to wait between asking and reading
     - Only with ``trigger``
   * - ``polling_interval``
     - How often a device in no group is polled: read, asked, or both
     - Only in no group. With a ``trigger``, any device that may have one; without, only a part that originates nothing: I\ :superscript:`2`\ C, SPI or a device file
   * - ``state_interval``
     - How often a GPIO input's levels are reported
     - GPIO inputs

A device in a group states no ``polling_interval``: the group's is its rate.
A device that is read and has a link *into* it
must state a ``trigger``: what is written to it is the question it answers.
A device that is only written -- a heater, a valve -- states none.

A device in no group that has to be polled and states no
``polling_interval`` is refused: one that is asked, or an I\ :superscript:`2`\ C, SPI or
device-file one that is read. So is a ``rectangular_wave``. The message names the
node::

    "imu" does not say how often it is to be polled: a device of type i2c says
    nothing until it is read. Give it a polling_interval, such as
    polling_interval: "1 s", or put it in a group, whose polling_interval it
    then has

A configuration written for tcspecial 0.4.0 or earlier may have such a node: it
was read as often as every 20 ms. To keep that, state ``polling_interval: "20
ms"``; a longer interval uses the bus and the processor less.

**When a device has gone.** A device that closes its connection, hangs up or
fails one read after another has nothing more to wait for. tcspecial logs the
failure, and then::

    camera: nothing more is read from it as it is now: to open it again, stop
    the node and start it

The rest of the vehicle goes on. Once the device is back, send ``STOP_NODE`` and
then ``START_NODE`` for that node, which opens it afresh. A device reached over
UDP is not connected to anything, so it needs neither: what it sends when it
comes back is read as before.

**The device types compared.**

.. list-table:: How each type of device's data reaches tcspecial
   :header-rows: 1
   :widths: 18 32 22 28

   * - Type
     - Sends without being asked
     - Can be asked
     - One read takes
   * - ``network`` (UDP)
     - Yes: datagrams
     - Yes: a datagram
     - One datagram
   * - ``network`` (TCP, Unix)
     - Yes: bytes
     - Yes: bytes
     - What has arrived
   * - ``serial``
     - Yes: bytes on the line
     - Yes: bytes
     - What has arrived, up to where a read of a line ends
   * - ``hdlc``
     - Yes: frames
     - Yes: a frame
     - One frame
   * - ``can``
     - Yes: frames
     - Yes: a frame
     - One frame
   * - ``rpmsg``
     - Yes: messages from the other core
     - Yes: a message
     - One message
   * - ``iio``
     - Yes: samples, at the device's own sampling rate
     - No: the buffer is read; what the device is configured with is in sysfs
     - What is in the buffer
   * - ``device-file``
     - What the file or device gives
     - Yes: bytes
     - What the file gives
   * - ``i2c``
     - No: the bus is clocked by tcspecial
     - Yes: a write, often a register number
     - ``read_size`` bytes, one bus transaction
   * - ``spi``
     - No: the bus is clocked by tcspecial
     - Yes: bytes clocked out
     - ``read_size`` bytes, one transfer
   * - ``gpio_in``
     - Yes: edges on watched lines, and levels every ``state_interval``
     - No: a datum at ``world-in`` asks for the levels now
     - One event per edge, or a report of every watched line
   * - ``gpio_out``
     - Only what it was driven to, passed on when it changes
     - No
     - The decision that changed the lines
   * - ``gpio_inout``
     - What it was driven to, passed on when it changes, and the last value
       it was told, every ``state_interval``
     - No
     - One decision
   * - ``app_dev``
     - Yes: whatever the program writes
     - No
     - One packet
   * - ``app_all_dev``
     - When gateway data arrives
     - By the data that arrives
     - One packet

.. list-table:: Which way to read a device
   :header-rows: 1
   :widths: 40 60

   * - The device
     - Configure it
   * - Sends on its own, as fast as it likes
     - No trigger, no group: each datum is read as it arrives
   * - Sends on its own; its readings are compared with others'
     - No trigger, in a group with the others: read together when the group is due
   * - Answers a request, quickly
     - ``trigger``, in a group: asked each interval, each reading answering the last interval's ask
   * - Answers a request, at a rate of its own
     - ``trigger`` and ``polling_interval``, in no group: asked every ``polling_interval``, and, on a part that sends, its answers read as they arrive
   * - A bus register or a device file, read at a rate of its own
     - ``polling_interval``, in no group: read every ``polling_interval``
   * - Answers a request after a known delay
     - ``trigger`` and ``read_delay``, in a group: asked, waited for and read in one pass
   * - A bus sensor that holds its last value (I\ :superscript:`2`\ C, SPI)
     - No trigger, in a group: each read is a bus transaction that returns the value
   * - Only written to -- a heater, a valve
     - No trigger, no group: it is driven, never read
   * - A program
     - ``app_dev`` to send of its own accord, ``app_all_dev`` to answer what the MOC sends

Lengths of Time
---------------

Every length of time a configuration states is a number, whitespace, and a
unit:

.. table:: The units
   :widths: auto

   =======  ============  ===============================
   Unit     What it is    Written
   =======  ============  ===============================
   ``us``   microseconds  ``250 us``
   ``ms``   milliseconds  ``500 ms``
   ``s``    seconds       ``3 s``, ``1.5 s``
   ``min``  minutes       ``15 min``
   ``h``    hours         ``6 h``
   ``d``    days          ``1 d``, ``0.5 d``
   ``w``    weeks         ``1 w``
   =======  ============  ===============================

The whitespace is required, and one or more characters of it will do: a tab
reads as a space does, and ``500  ms`` is ``500 ms``. It is what makes the two
halves two things rather than one string to be taken apart -- a value is read
by splitting it, not by knowing every unit there is and looking for one at the
end -- and it leaves the number free to grow a notation of its own without the
unit having to be told from the digits.

The number is decimal, whole or a fraction, and underscores among the digits
mean nothing: ``1_000 ms``, ``1.5 s`` and ``1500 ms`` are one length of time
written three ways. What is kept is whole microseconds, rounded to the
nearest. There is no hexadecimal and none is planned, and no sign or
exponent.

Minutes are ``min`` and never ``m``: a single ``m`` is one letter from ``ms``
and a thousand-fold apart from it, and a slip of a finger would have made a
reading taken sixty thousand times less often with nothing in the file to say
so. ``m`` is refused and tells you which of the two to write. So are a month
and a year -- ``mon``, ``mo``, ``month``, ``y``, ``yr``, ``year`` -- which are
not lengths of time at all: a month needs a calendar and a timezone that
nothing aboard carries, and a span of about that size is written exactly, as
``30 d``. ``µs`` is refused in favour of ``us``, this being a grammar of ASCII.

Nought is refused in every unit, and so is a fraction that rounds to it: a
schedule asking to be run every nought seconds is asking to be run again
before it has finished. Where a configuration does mean "as fast as that
can be done" it says so in a word: a simulated device's ``packet_interval``
and ``segment_interval`` take ``continuous``, and nought is refused there as
everywhere else. A word rather than ``0 s`` because nought is the one value a
file arrives at by accident -- an interval worked out to nothing, a field
cleared to a zero -- and the fastest thing this software does is not something
to ask for by accident.

A **timeout** takes all of that and one word besides -- ``none``, a read that
does not time out at all -- and that word is the whole of the difference
between the two. Which an attribute takes is written down beside the
attribute, in the node description tree, as its ``kind``: ``interval`` or
``timeout``.

.. code-block:: yaml

   device_groups:
     - name: every_half_second
       polling_interval: "500 ms"

   devices:
     - type network:
         # Sends on its own: nothing here about timing. A TCP device is a
         # stream, so it says where a packet ends: twelve bytes at a time.
         - device: auto-send
           protocol: tcp
           address: 127.0.0.1:5000
           max_length: 12
           read_timeout: none

         # Answers a request: the trigger is the question, and the group it
         # is in is how often the question is asked.
         - device: triggered-send
           protocol: tcp
           address: 127.0.0.1:5001
           max_length: 12
           read_timeout: none
           group: every_half_second
           trigger: '"READ\r"'      # text, so a C string

A file that gives one device two clocks is refused rather than run: a
device in a group that states a ``polling_interval`` as well has not said
which rate it is read at, and either guess would operate it in a way nobody
asked for.

A configuration from 0.4.0 or before says ``interval`` in a device group, and
``trigger_interval`` or ``poll_interval`` on a node. All three are
``polling_interval`` now: rename them. The old names are refused, saying so.

A datagram device -- ``udp`` or ``unix_dgram`` -- may be triggered. Its
trigger goes to the address the node states, and the answer comes back to the
handler's own socket, so the device is asked before it has said anything.

Tcspecial counts the triggers it sends apart from the data it carries, which
``QUERY_NODE`` reports: a node whose asks climb while nothing arrives is
one whose device is not answering. The triggers that would not go are counted
apart again, since a device that has gone away and a handler that has stopped
asking are different things -- and a handler goes on asking through either.

A datagram device that is asked or driven is read only from the address its
node states, host and port exactly, or the path. A datagram from anywhere else
is turned away rather than taken as the device's reading, and counted as
``strangers`` in what ``QUERY_NODE`` reports. A count that climbs is something
else on the network sending to that node -- or the device itself, answering
from another address than the one its node states, a host with several
answering from the wrong one, which is fixed by binding the device to the
address its node states.

A datagram device that speaks first is learnt from what arrives, so the
first sender the handler hears is taken for it, whoever that is. Its node
says where it sends from with ``sends_from``, and is then read from there
alone, strangers counted as above:

.. code-block:: yaml

   - type network:
       - device: sounder_feed
         protocol: udp
         address: 0.0.0.0:7000
         sends_from: 10.0.0.7:7001

``sends_from`` is a host and a port over ``udp`` -- an IP address, not a name
-- and a path over ``unix_dgram``, and never the node's own address, which is
where the handler waits. It is refused on a stream or a raw socket, which are
connected and so know their other end already, and on a datagram device that
is asked or only driven, which is reached at its address and read only from
there. Without it, a device that restarts from a new port is heard again at
once; with it, the device must send from the address it names. tcs-sim sends
from there when it simulates the device, and a simulator file that names a
``own_address`` for it as well is refused.

A Network Device
-----------------
Keyword ``type network``. A socket, which the transport decides the shape of.

.. list-table:: The attributes of a network device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``protocol``
     - tcp | udp | unix_stream | unix_dgram | raw
   * - ``address``
     - where this device is reached: the host and the port together, as
       127.0.0.1:5000 ([::1]:5000 for an IPv6 address), as every address in a
       configuration is written; over unix_stream or unix_dgram, the path of
       the socket, which has no port; over raw, the host alone
   * - ``ip_protocol``
     - with raw, and only then: the IP protocol number the device's datagrams
       carry, 1 to 254
   * - ``sends_from``
     - with udp or unix_dgram, on a device that speaks first: where it sends
       from, and so the one address it is read from. Optional

Which end waits and which reaches out follows from the transport, and for a
datagram from which end speaks first. A stream is connected, so the handler
reaches out to the address. A datagram device that is read and has no
``trigger`` speaks first, so its handler waits at the address and learns
where the device is from the first packet that arrives. Any other datagram
device -- one that is asked, or one that is only written, as a heater or a
valve is -- is spoken to first, so it is the device that waits at the
address, and the handler sends there from a socket of its own, which is where
an answer comes back to.

A ``tcp`` or ``unix_stream`` socket is a stream of bytes with no packets of
its own, as a serial line is, so a node on one says where one of its packets
ends: ``max_length``, and ``read_timeout``, ``terminators`` or
``length_prefix``, exactly as a line says it -- see `A Serial Device`_. What
arrives is held until the packet is done, and is then sent on as one, so a
record split across two segments is not sent as two halves:

.. code-block:: yaml

   - type network:
       - device: logger
         protocol: tcp
         address: 10.0.0.9:7000
         max_length: 512
         terminators: '"\r\n"'
         read_timeout: 1 s

A datagram is a packet already, so a ``udp``, ``unix_dgram`` or ``raw`` node
that gives these attributes is refused.

``raw`` is for a device that speaks IP and nothing above it: no UDP header
and no ports, the ``ip_protocol`` number being what says which datagrams are
its. It takes an ``address``, a host with no port, and an ``ip_protocol``.
253 and 254 are the numbers set aside for experiments; the rest are IANA's.
tcspecial opens a raw socket of that protocol, connected to the address, so it
hears only that device and sends only to it, and a datagram read is handed
on without its IP header. A raw socket needs ``CAP_NET_RAW``, which tcspecial
must be given (``setcap cap_net_raw+ep``); without it, the node is refused as
it opens, saying so. tcs-sim does not simulate a raw device -- on one host
every raw socket of a protocol hears every datagram of it, its own included --
and refuses a simulator file that asks it to.

.. code-block:: yaml

   - type network:
       - device: sounder
         protocol: raw
         ip_protocol: 253
         address: 10.0.0.7

A Device File
-------------
Keyword ``type device-file``. A file in the filesystem, opened and read as
the data comes.

.. list-table:: The attribute of a device file
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the device the handler opens

Nothing else: a plain device has no terms to be set and no address to be
reached at. A device cannot be triggered -- tcspecial opens it and reads it,
and there is nothing to write a request to.

The simulator plays a device file with a file of text. It makes a regular file
at ``path`` and adds a packet of lorem ipsum to it every packet interval, at the
pace and with the faults its simulator file gives, until the text runs out,
about 2900 bytes of it. tcspecial reads what has been added each time it looks,
so the data comes for a while and then stops. The file is removed when the
simulator stops, whether by its ``Quit All`` button or by a signal (see `The
tcs-sim window <tcs-sim.html#the-tcs-sim-window>`__); a file left by one killed
outright holds a prefix of the text, and the next start replaces it. Where
something else is already at ``path`` -- a real device, or a file the simulator
did not write -- the simulator leaves it alone and says so, rather than writing
over it. A device-file node is a real device under every simulation mode,
whether or not tcs-sim's file of text is what it opens: see `Simulated, Dummy or
Real Devices: simulate`_.

Three other types are reached through a device file too and are not
device-file nodes in this sense: a serial line, a bus and a SPI peripheral
each have terms of their own, which is why each has a type of its own below.

A CAN Device
-------------
Keyword ``type can``. **Supported**, as flown against the kernel's virtual
bus: see `Supported and experimental interfaces`_. A device on a CAN bus,
which is not a device file at all: a CAN controller is a network interface,
and a device on it is addressed by the identifier its frames carry.

.. list-table:: The attributes of a CAN device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``interface``
     - the controller: can0, or vcan0 for the kernel's virtual bus
   * - ``can_id``
     - the identifier this device's frames carry, decimal or 0x
   * - ``can_fd``
     - true | false, default false -- CAN FD frames rather than classic CAN,
       which is also what lets a packet be longer than eight bytes
   * - ``loopback``
     - true | false, default true -- whether the controller gives frames to
       other sockets on this host, which is what lets tcs-sim simulate the
       device

Both halves of where it is are required. Several devices commonly share one
bus and differ only in the identifier, which is the arrangement an
I\ :superscript:`2`\ C device has, so two devices may name one ``interface``
and may not share a ``can_id``: two handlers filtering on one identifier would
each read the other's frames.

A frame is its own length and carries eight bytes, or sixty-four as CAN FD,
and CAN does not fragment -- so a ``read_size`` larger than a frame is
refused where the file is read rather than discovered a frame at a time. The
simulator's segment settings still apply: a simulated device's packet may
go as several frames, each a segment.

A CAN device may be triggered, unlike a device on an
I\ :superscript:`2`\ C bus. The handler sends its trigger with the same
identifier, and the socket does not receive its own frames, so a handler never
reads back the trigger it just sent.

The simulator joins the same bus as another member of it, so both ends are
real -- the one type whose dummy device is as faithful as a socket.
What it cannot do is make the bus: a virtual one needs

.. code-block:: console

   $ sudo ip link add dev vcan0 type vcan
   $ sudo ip link set dev vcan0 up

and tcs-sim says exactly that if the interface is not there, as it does for the
I\ :superscript:`2`\ C stub module. tcs-helpers' ``bin/mkvcan`` runs both, after
removing any virtual bus left from a previous run, so

.. code-block:: console

   $ make mkvcan

is the shorter way to the same place. Either needs root -- the script asks for
it through sudo -- and neither survives a reboot, so the bus is something a
session makes again. ``make rmvcan`` removes the buses and leaves the driver
loaded, which is both the undoing of ``make mkvcan`` and the first thing it
does itself.

The second command is the one that gets forgotten, and a bus made without it
is worse than no bus at all: a socket binds to an interface that is down
without complaint, and the send then fails with ``ENETDOWN``. So the tests
take a bus that is down as no bus and skip, rather than fail in a way that
reads as a bug in the endpoint. Note that a virtual bus has no carrier and so
reports its operational state as ``UNKNOWN`` whether it is up or not, the way
the loopback interface does -- the ``UP`` to look for is the flag ``ip link``
prints in the angle brackets:

.. code-block:: console

   $ ip -brief link show type vcan
   vcan0            UNKNOWN        <NOARP,UP,LOWER_UP>

``tcspecial/tests/kernel-dummies.rs`` flies `The can example`_ on such a bus,
playing the motor itself with a socket of its own rather than with tcs-sim: a
frame it puts on the bus reaches the ground, and a command the ground sends
reaches it as a frame. ``sudo ../tcs-helpers/bin/mk-kernel-dummies
--on-this-host can`` makes the bus; see `Making the Kernel's Dummy Devices`_.

An Evdev Device
----------------
Keyword ``type evdev``. **Experimental, not yet supported**: see
`Supported and experimental interfaces`_. A hand controller's absolute
axes -- a joystick's, a drive stick's, a throttle's -- read through the
event device its driver gives, ``/dev/input/eventN``, whether the
controller is USB, Bluetooth or wired to the board. Called ``evdev``, the
kernel's name for the interface, because ``input`` already means a vote's
inputs.

.. list-table:: The attributes of an evdev device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the event device: best a stable name such as
       /dev/input/by-id/usb-Example_Stick-event-joystick, since the numbers
       of eventN follow the order devices are found in
   * - ``axes``
     - the axes each reading reports, in order, each its Linux name, from
       ABS_X to ABS_MISC, and the ``minimum`` and ``maximum`` the device
       must state for it

For example, a stick whose X runs from -100 to 100 and whose Y, a throttle,
runs from 0 to 100, read twenty times a second:

.. code-block:: yaml

   devices:
     - type evdev:
         - manufacturer unknown:
             - part unk-1:
                 - device: stick
                   path: /dev/input/by-id/usb-Example_Stick-event-joystick
                   polling_interval: 50 ms
                   axes:
                     - { axis: ABS_X, minimum: -100, maximum: 100 }
                     - { axis: ABS_Y, minimum: 0, maximum: 100 }
                   world-out:
                     - gateway.stick

In XML each axis is an ``<axes>`` element:
``<axes><axis>ABS_X</axis><minimum>-100</minimum><maximum>100</maximum></axes>``.

What to expect:

1. A reading is each axis's value as the stick stands now, four bytes an
   axis, a signed number, most significant byte first, in the order of
   ``axes``: eight bytes for the stick above. So it states no
   ``read_size``. A stick held still still gives a reading, and a reading
   never falls behind the stick.
2. Nothing announces a reading, so the node is read at its
   ``polling_interval``, or its group's, as an I\ :superscript:`2`\ C
   device is. With neither it is read on every pass.
3. When tcspecial opens the device it checks each axis is there with the
   range given. One that is missing, or states another range, is refused,
   naming the axis and both ranges: what converts the reading is written
   for the range given, and a stick with another one would turn a full
   deflection into the wrong number.
4. It is only read. It has no ``moc-in``, so a link into it, a ``trigger``
   or an ``init`` is refused when the configuration is checked: force
   feedback, lights and buttons are not supported.
5. Two tcspecials may read one stick, each its own axes: an event device is
   not locked against another, as a serial line is.

To find a controller's axes and ranges, ``evtest`` lists them, as
``Event code 0 (ABS_X)`` with its ``Min`` and ``Max``, and so does ``cat
/proc/bus/input/devices``, more tersely.

On a desk, tcs-sim plays the controller in one of two ways:

1. With no ``sim_address``, tcs-sim makes an event device through the
   kernel's ``uinput``, named ``tcs-sim`` and the joystick's name, and
   makes the node's ``path`` a link to it. Run ``sudo
   ../tcs-helpers/bin/mkuinput --on-this-host`` once after each boot
   first: it lets you make event devices and gives you the ones tcs-sim
   makes. Without it, tcs-sim says the event device cannot be made and
   names the script.
2. With a ``sim_address``, tcs-sim sends its readings there, four bytes
   an axis, and nothing is made.

Either way, the simulator file's ``connects`` joins each axis to a
terminal of the world from minus one to one, such as a joystick's,
``connects: { ABS_X: joystick_3_4.x, ABS_Y: joystick_3_4.y }``, which is
scaled to the axis's range; one axis may name its terminal alone. With no
``connects``, each axis moves to a random value in its range every packet
interval. Two tcspecials reading one joystick, each its own axis, read one
event device, so the two must give an axis they share the same range.

A Phc Device
------------
Keyword ``type phc``. **Experimental, not yet supported**: see `Supported
and experimental interfaces`_. A PTP hardware clock, ``/dev/ptpN``: a clock
a network interface or a timing card keeps, which the Precision Time
Protocol steers. A phc node reads it for its time and for how far it is
from the computer's own clock, so that the ground can tell whether the two
agree. Called ``phc``, as the kernel and linuxptp call the clock.

.. list-table:: The attributes of a phc device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the clock: ``/dev/ptpN``, or better a stable name a udev rule gives
       it, since the numbers of ptpN follow the order clocks are found in

For example, the clock of the network interface ``eth1``, read once a
second:

.. code-block:: yaml

   devices:
     - type phc:
         - manufacturer unknown:
             - part unk-1:
                 - device: payload_clock
                   path: /dev/ptp0
                   polling_interval: 1 s
                   world-out:
                     - gateway.payload_clock

To find the clock of an interface:

1. Run ``ethtool -T eth1``. Its ``PTP Hardware Clock:`` line gives the
   clock's number, ``0`` for ``/dev/ptp0``; ``none`` means the interface
   has no clock of its own.
2. Check the name: ``cat /sys/class/ptp/ptp0/clock_name`` gives the
   driver's name for it, such as ``igb`` or ``iwlwifi-PTP``.
3. Give the user tcspecial runs as read access to ``/dev/ptp0``, which is
   commonly root's or the ``clock`` group's. Reading is all it needs.

What to expect:

1. A reading is sixteen bytes: the clock's time, then its offset from the
   system's realtime clock (the clock's time less the system's), each in
   nanoseconds, a signed number, most significant byte first. So it
   states no ``read_size``. A clock PTP steers keeps TAI, which is ahead of
   the system's UTC by the leap seconds, 37 s since 2017: an offset of
   about 37 000 000 000 is a clock in step, not one 37 s out.
2. When tcspecial opens the clock it finds the most precise way the
   driver gives of reading it together with the system's clock, and says
   in its log which: a precise cross-timestamp, the clock read between
   close readings of the system's, or the clock read between readings of
   the system's. The first is good to nanoseconds; the last, to a few
   microseconds.
3. Nothing announces a reading, so the node is read at its
   ``polling_interval``, or its group's, as an I\ :superscript:`2`\ C
   device is.
4. It is only read. It has no ``moc-in``, so a link into it, a ``trigger``
   or an ``init`` is refused when the configuration is checked: setting
   and steering the clock are left to ``ptp4l`` and ``phc2sys``.
5. Two tcspecials may read one clock: a clock is not locked against
   another, as a serial line is.

On a desk, give the node a ``sim_address``, and tcs-sim sends its readings
there, in the same sixteen bytes. Its dummy device is the clock of a
``netdevsim`` device, which ``sudo ../tcs-helpers/bin/mk-kernel-dummies
--on-this-host phc`` makes and gives you (see `Making the Kernel's Dummy
Devices`_), and which ``tcspecial/tests/kernel-dummies.rs`` flies it
against. Its time starts at nought when it is made, so its offset is about
minus the time since 1970. tcs-sim cannot make or drive one, so a
simulator file that simulates a phc device with no ``sim_address`` is
refused, saying to give one.

A V4l2 Device
-------------
Keyword ``type v4l2``. **Experimental, not yet supported**: see `Supported
and experimental interfaces`_. A camera, or any other video capture device,
``/dev/videoN``, read through Video4Linux2 (V4L2), the kernel's video
interface. A v4l2 node takes the camera's newest frame each time it is
read, and sends it on whole. Called ``v4l2``, as the kernel calls the
interface.

.. list-table:: The attributes of a v4l2 device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the camera: ``/dev/videoN``, or better a stable name under
       ``/dev/v4l/by-id``, since the numbers of videoN follow the order
       devices are found in
   * - ``width``, ``height``
     - the frame's size, in pixels: one of the sizes the camera lists for
       the pixel format
   * - ``pixel_format``
     - V4L2's four-character code for the pixel format, such as ``GREY``,
       ``YUYV`` or ``MJPG``: exactly four characters, a shorter one padded
       with spaces as V4L2 pads it (``"Y16 "``)
   * - ``buffers``
     - optional: how many buffers the camera streams into, from 2 to 32;
       2 where it is not given

For example, a small grey image from a USB camera, taken every ten seconds:

.. code-block:: yaml

   devices:
     - type v4l2:
         - manufacturer unknown:
             - part unk-1:
                 - device: star_camera
                   path: /dev/v4l/by-id/usb-unknown-video-index0
                   width: 160
                   height: 120
                   pixel_format: GREY
                   polling_interval: 10 s
                   world-out:
                     - gateway.star_camera

To choose the terms for a camera:

1. Run ``v4l2-ctl --list-devices`` (from the ``v4l-utils`` package). It
   lists each camera and its devices; a camera often has two, the first
   for its frames and the second for metadata. Use the first, and its
   name under ``/dev/v4l/by-id`` (``ls -l /dev/v4l/by-id``).
2. Run ``v4l2-ctl --list-formats-ext -d /dev/video0``. It lists each pixel
   format the camera gives and the sizes it gives it in. Choose one, and
   give its four characters as ``pixel_format`` and a size as ``width``
   and ``height``.
3. Check the frame is small enough: a frame may be no more than 32768
   bytes. A ``GREY`` frame is one byte a pixel, so 160 by 120 is 19200
   bytes; ``YUYV`` is two, so 128 by 128 is 32768, the most. A larger
   frame of one of those formats is refused when the configuration is
   loaded, saying how large it is. A compressed format, such as ``MJPG``,
   is held to it when the camera is opened, by the most the camera says a
   frame may be.
4. Give the user tcspecial runs as read and write access to the device,
   which is commonly the ``video`` group's: ``sudo usermod -aG video
   <user>``, then log in again.

What to expect:

1. When tcspecial opens the camera it asks it for exactly the frame the
   node states, and says in its log what the camera is and what it
   streams. A camera that gives a different size or format, perhaps the
   nearest it has, is refused, naming what it gave: change ``width``,
   ``height`` or ``pixel_format`` to one of the frames step 2 listed.
2. A reading is one whole frame, as the camera gives it, with no header:
   so it states no ``read_size``. Each time the node is read -- at its
   ``polling_interval``, or its group's -- it takes the newest frame the
   camera has finished, and gives the older ones back unread. Where the
   camera has finished none since the last reading, there is no reading.
3. It is only read. It has no ``moc-in``, so a link into it, a ``trigger``
   or an ``init`` is refused when the configuration is checked; the
   camera's controls, such as exposure, are not supported.
4. Only one tcspecial can read a camera: V4L2 refuses a second that tries
   to start a stream, and that one's node fails to open.

On a desk, give the node a ``sim_address``, and tcs-sim sends its frames
there, each as one datagram. Its dummy device is a camera of ``vivid``,
the kernel's video test driver, which ``sudo
../tcs-helpers/bin/mk-kernel-dummies --on-this-host v4l2`` makes and gives
you (see `Making the Kernel's Dummy Devices`_), and which
``tcspecial/tests/kernel-dummies.rs`` flies it against. It shows
``vivid``'s colour bars. tcs-sim cannot make or drive one, so a simulator
file that simulates a v4l2 device with no ``sim_address`` is refused,
saying to give one.

A Usb Device
------------
Keyword ``type usb``. **Experimental, not yet supported**: see `Supported
and experimental interfaces`_. A USB device with a protocol of its own,
which no kernel driver knows -- a spectrometer, a data logger, a motor
controller -- read and written through its own USB endpoints, the
numbered channels USB moves data on. tcspecial reaches it through usbfs,
the kernel's raw access to USB devices, as libusb does. A device the
kernel has a driver for is reached through that driver's type instead: a
USB serial adapter as ``serial``, a USB joystick as ``evdev``, a USB
camera as ``v4l2``.

.. list-table:: The attributes of a usb device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``vendor``, ``product``
     - its vendor and product IDs, as ``lsusb`` shows them either side of
       the colon: ``0x1209`` and ``0x0001``
   * - ``serial``
     - optional: its serial number, as ``lsusb -v`` shows it under
       ``iSerial``; needed where two devices with the same IDs are plugged
       in
   * - ``in_endpoint``
     - optional: the USB endpoint its readings are read from, an IN
       endpoint, ``0x81`` to ``0x8f``
   * - ``out_endpoint``
     - optional: the USB endpoint what reaches its ``moc-in``, a
       ``trigger`` and an ``init`` are sent to, an OUT endpoint, ``0x01``
       to ``0x0f``
   * - ``read_size``
     - with ``in_endpoint``, and only with it: how many bytes one transfer
       from it asks for

At least one of ``in_endpoint`` and ``out_endpoint`` is needed.

For example, a spectrometer asked for a spectrum every ten seconds:

.. code-block:: yaml

   devices:
     - type usb:
         - manufacturer unknown:
             - part unk-1:
                 - device: spectrometer
                   vendor: 0x1209
                   product: 0x0001
                   in_endpoint: 0x81
                   out_endpoint: 0x02
                   read_size: 512
                   trigger: "READ\r"
                   polling_interval: 10 s
                   world-out:
                     - gateway.spectrometer

To choose the terms for a device:

1. Plug it in and run ``lsusb``. Find its line, and give the two numbers
   before its name, ``ID 1209:0001``, as ``vendor: 0x1209`` and
   ``product: 0x0001``.
2. Run ``lsusb -v -d 1209:0001`` (with your device's IDs). Under its
   interface, each ``Endpoint Descriptor`` gives a ``bEndpointAddress``,
   such as ``0x81  EP 1 IN``, and a ``Transfer Type``. Choose the IN one
   it sends readings on as ``in_endpoint`` and the OUT one it is
   commanded on as ``out_endpoint``; each must be ``Bulk`` or
   ``Interrupt``.
3. Give ``read_size`` as the most one reading may be. Where the device's
   readings are always one size and a whole number of its packets
   (``wMaxPacketSize``, from the same listing), give exactly that size:
   the device then ends a transfer only by filling it.
4. Check the interface's driver: ``lsusb -t`` lists it after
   ``Driver=``. ``[none]`` is what is wanted; an interface a driver holds
   is refused, naming the driver.
5. Give the user tcspecial runs as read and write access to the device
   with a udev rule, such as this line in
   ``/etc/udev/rules.d/70-spectrometer.rules``, with your IDs and user:
   ``SUBSYSTEM=="usb", ATTR{idVendor}=="1209", ATTR{idProduct}=="0001",
   OWNER="tcspecial", MODE="0600"``. Then run ``sudo udevadm control
   --reload``, and unplug the device and plug it in again.

What to expect:

1. When tcspecial opens the device it finds it by its IDs, claims the
   interfaces its USB endpoints are on, and says in its log which device
   it is and where. With no device plugged in, or two and no ``serial``,
   the node fails to open, saying so and listing the serial numbers it
   found.
2. A reading is what one transfer from ``in_endpoint`` brings: up to
   ``read_size`` bytes, ended sooner where the device sends a short
   packet. The device sends on its own, and is read as its data arrives;
   give a ``trigger`` and a ``polling_interval`` to ask it instead.
3. What reaches ``moc-in`` is sent to ``out_endpoint`` as one transfer.
   One that arrives while the last is still being sent is dropped, and
   the log says so.
4. A line out of a node with no ``in_endpoint``, or into one with no
   ``out_endpoint``, is refused when the configuration is checked; so is
   a ``trigger`` or an ``init`` with no ``out_endpoint``. Mark the
   terminal it does not use optional, as ``moc-in-optional: "true"``.
5. Only one tcspecial can use a device: usbfs gives an interface to the
   first that claims it, and the second's node fails to open.

On a desk, tcs-sim plays the device in one of two ways:

1. With no ``sim_address``, tcs-sim plays it on ``dummy_hcd``, the
   kernel's dummy USB host controller, through ``raw_gadget``, with the
   node's IDs, serial number and endpoints, so that tcspecial finds it on
   the bus as it would the hardware. Run ``sudo
   ../tcs-helpers/bin/mk-kernel-dummies --on-this-host usb`` once after
   each boot first (see `Making the Kernel's Dummy Devices`_); without it,
   tcs-sim says the device cannot be played and names the script. A run
   plays one such device: ``dummy_hcd`` has one device controller, so a
   second with no ``sim_address`` is refused, naming both. A device played
   stays on the bus until tcs-sim ends.
2. With a ``sim_address``, tcs-sim sends its readings there, each as one
   datagram, and takes what tcspecial sends.

A Bluetooth Device
------------------
Keyword ``type bluetooth``. **Experimental, not yet supported**: see
`Supported and experimental interfaces`_. One value of a Bluetooth Low
Energy sensor -- a thermometer's temperature, a heart-rate strap's rate --
read, taken as the sensor notifies it, or written. The value is one
*characteristic* on the sensor, inside a *service*, each named by a UUID.
tcspecial reaches it through the kernel's Bluetooth sockets, speaking the
attribute protocol (ATT) itself, with no bluetoothd or library between.

.. list-table:: The attributes of a bluetooth device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``adapter``
     - the Bluetooth adapter it is reached through, as ``bluetoothctl
       list`` shows it: ``hci0``
   * - ``address``
     - the sensor's device address, six pairs of hexadecimal digits with
       colons between: ``"C4:7C:8D:6A:3E:91"``
   * - ``address_type``
     - ``public``, an address the sensor's maker registered, or
       ``random``, one the sensor made itself
   * - ``service``
     - the UUID of the service the value is in: four hexadecimal digits
       for one the Bluetooth SIG assigned, ``"1809"`` for Health
       Thermometer, or all 128 bits,
       ``6e400001-b5a3-f393-e0a9-e50e24dcca9e``
   * - ``characteristic``
     - the UUID of the characteristic that is the value, written as
       ``service`` is: ``2a1c`` for Temperature Measurement
   * - ``notify``
     - optional: ``true`` to take the value as the sensor notifies it,
       rather than read it every ``polling_interval``. Default ``false``
   * - ``duplicate_uuid``
     - optional: what is done where a UUID names more than one service, or
       more than one characteristic in the service: ``refuse``, the
       default, or ``first``, which takes the one the sensor lists first

Quote a UUID of four digits, ``"1809"``, so that YAML reads it as text
and not as a number.

For example, a thermometer read every ten seconds:

.. code-block:: yaml

   devices:
     - type bluetooth:
         - manufacturer unknown:
             - part unk-1:
                 - device: thermometer
                   adapter: hci0
                   address: "C4:7C:8D:6A:3E:91"
                   address_type: public
                   service: "1809"
                   characteristic: 2a1c
                   polling_interval: 10 s
                   world-out:
                     - gateway.thermometer

To choose the terms for a sensor:

1. Run ``bluetoothctl list`` and give the adapter's name, ``hci0``, as
   ``adapter``.
2. Run ``sudo btmgmt find`` with the sensor advertising. Its line gives
   its address and, after ``type``, ``LE Public`` or ``LE Random``: give
   them as ``address`` and ``address_type``.
3. Find the service and characteristic in the sensor's datasheet, or by
   connecting to it once with ``bluetoothctl``: ``connect`` and its
   address, then ``menu gatt`` and ``list-attributes``. Each
   characteristic is listed under its service with its UUID. Give
   ``disconnect`` when done: tcspecial cannot connect while bluetoothd
   holds the sensor.
4. Choose how the value is had: ``notify: true`` where the sensor
   notifies it, as a heart-rate strap does, and a ``polling_interval``
   otherwise.
5. Run tcspecial as a user that may use the adapter. On most systems
   that needs no more; where it does, the log says so.

What to expect:

1. When tcspecial opens the device it connects to the sensor, finds the
   service and the characteristic by their UUIDs, and says in its log
   which value it is and through which adapter. With the adapter down,
   the sensor out of range, or bluetoothd connected to it, the node fails
   to open, saying which and what to do.
2. A characteristic that does not allow what the node does with it is
   refused as it opens: one read needs the Read property, one notified
   the Notify property, and one with a line into ``moc-in``, a
   ``trigger`` or an ``init`` the Write property. ``bluetoothctl``'s
   ``list-attributes`` and ``attribute-info`` show which it has.
3. A reading is the characteristic's whole value, as the sensor gives
   it, up to 512 bytes: read every ``polling_interval``, or the newest
   notification each time one arrives.
4. What reaches ``moc-in`` is written to the characteristic. One that
   arrives before the sensor has answered the last is dropped, and the
   log says so.
5. tcspecial does not pair. A value the sensor gives only over a paired
   link is refused, saying so.
6. Only one node may use a sensor through one adapter, whichever
   characteristic it wants: the kernel gives the sensor's connection to
   one program. Two that name one address and adapter are refused when
   the configuration is checked.

On a desk, give the node a ``sim_address``, and tcs-sim sends its
readings there, each as one datagram, and takes what tcspecial writes.
There is no dummy Bluetooth sensor yet, so a simulator file that
simulates a bluetooth device with no ``sim_address`` is refused, saying
to give one.

A GPIO Device
--------------
Keywords ``type gpio_in``, ``type gpio_out`` and ``type gpio_inout``.
**Supported**, as flown against the kernel's simulated chip: see `Supported
and experimental interfaces`_. A set of discrete lines -- a deployment switch,
an arming line, a device's own "alive" line -- watched for changes; a set of
circuits driven -- a heater, a valve, a latch; or a set driven whose state
the ground is told on a beat.

The type says which, and so which terminals the node has:

.. list-table:: The three GPIO types
   :header-rows: 1
   :widths: 25 75

   * - Type
     - What its lines do
   * - ``gpio_in``
     - lines watched. What they say is world data, out of world-out to the
       ground; a datum arriving at world-in asks for what the lines are now
   * - ``gpio_out``
     - lines driven. What arrives at moc-in -- a thermostat's decision, a
       command from the ground -- is what they are driven to, and a value that
       changes them goes on out of moc-out, to whatever they drive
   * - ``gpio_inout``
     - lines driven as a gpio_out's are, and reported: every state_interval the
       last value they were told goes out of world-out, towards the ground. A
       heater a thermostat switches, whose state the ground follows. Its links
       out say which terminal they leave by

A file that still says ``type gpio``, or ``direction``, is refused and told
the three types: one ``gpio`` with a direction was what there was, and it
drew driven lines with a device's terminals, a sink for moc data and a
source for world data, when what goes through them is moc data both ways.

.. list-table:: The attributes of a GPIO device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the chip: /dev/gpiochip0
   * - ``lines``
     - the offsets, separated by commas or spaces, decimal or 0x. Required
   * - ``edge``
     - rising | falling | both | none, default both. Watched lines only
   * - ``bias``
     - none | pull_up | pull_down, default none. Watched lines only
   * - ``debounce``
     - how long a line must be steady before a change counts, as a length of
       time: 50 us. Default none, applied by the kernel, watched lines only
   * - ``state_interval``
     - how often to report what the watched lines are, or what a gpio_inout's
       lines were last told. Required of a gpio_in and a gpio_inout
   * - ``init``
     - what driven lines start at, as a trigger is written: '"0"'. gpio_out and
       gpio_inout only
   * - ``sim_address``
     - where tcs-sim answers for the lines over UDP when they are simulated, a
       loopback address and port: 127.0.0.1:5204. Optional; used under
       simulate: some or all instead of the chip, and not under none

**How lines are watched.** A ``gpio_in`` reports what its lines are every
``state_interval``, which it has to state: one unsigned whole number, the
narrowest of ``u8``, ``u16``, ``u32`` and ``u64`` with a bit for each line, bit
0 the first line the node lists. The first report is due as the node opens,
and a datum arriving at ``world-in`` asks for one at once, whatever the datum
says. A line that changes and changes back within one interval goes unseen;
the interval is how fine the configuration looks. There are no edges: a file
that states ``edge`` is refused and told to take it out.

The watching terms are refused outright on a ``gpio_out`` rather than
ignored: a bias, a debounce or a report of a line nothing reads is a file
saying something it does not mean, and the usual cause is a set of lines
turned into a ``gpio_out`` with its other words left as they were. A
``gpio_inout`` takes ``state_interval`` alone of them, for its report.

This is the one type whose device data is made rather than carried: a line
has no bytes, it is high or low, and a set of lines is that one number. It
states no ``read_size``, its width being its lines', and one that states one
is refused.

Two devices may watch one chip and may not watch one line: the kernel gives a
line to one request at a time, so the second handler's start would fail.

Driven lines are driven by one unsigned whole number, a bit for each line:
the narrowest of ``u8``, ``u16``, ``u32`` and ``u64`` with room for them, bit 0
the first line the node lists, so lines ``3,4,5`` are the low three bits of a
``u8``. A thermostat driving a one-line switch states ``type-out: "u8"`` and
sends 1 or 0. A number of another width, or with a bit set where the node has
no line, is refused rather than guessed at: the thing on the other end is a
heater. The lines are set together, in one call, which is also how the kernel
counts them, by their place in the request. What a ``gpio_inout`` reports is
the same number.

The same value arrives over and over, and that is deliberate. A thermostat
asserts its decision on every sample rather than only when it changes, so the
lines are held at what the vehicle last decided and a decision that went
missing is corrected on the next sample instead of standing until the
temperature crosses the other threshold. What goes on out of ``moc-out`` is
the transitions only, as a log and a ground link are sent them, so a reader
still sees when the heaters actually switched.

A GPIO device cannot be triggered: watched lines report on their
``state_interval`` and are asked by what arrives at ``world-in``, and driven
lines are set by what arrives at ``moc-in``.

The simulator moves lines through the kernel's ``gpio-sim``, which it finds
rather than makes: loading the module and making a chip need root, and tcs-sim
says so if there is none. tcs-helpers' ``bin/mkgpio`` makes one and prints the
node it became, which is numbered as chips appear and so has to be read off the
run rather than assumed; tcs-helpers' ``bin/rmgpio`` takes it away again. The
packet and segment sizes mean nothing to a simulated set of discretes, and
neither do the faults -- there are no bytes to drop or corrupt; what it does is
pull each of its watched lines the other way every packet interval, and watch
its driven lines for what the vehicle drives them to.

A node that gives ``sim_address`` needs no chip in a simulated run: tcspecial
drives and watches its lines over UDP at that address, and tcs-sim answers
there, by the same rules. One datagram is one state of the lines, an ASCII
``1`` or ``0`` for each in the order of ``lines``, lowest first -- ``10`` for
lines 4 and 5 with 4 asserted -- both ways: what the vehicle drives its lines
to, and what watched lines are, which tcs-sim sends whenever they change.
tcspecial says hello with an empty datagram, so that tcs-sim knows where to
answer, and keeps the last state tcs-sim sent as what the lines are.
Everything else -- reports, ``state_interval``, what is passed on by
``moc-out`` -- is as it is on a chip. Under ``none``, the
flight setting, the chip is opened.

``tcspecial/tests/kernel-dummies.rs`` flies `The gpio example`_ on such a chip,
pulling and reading its lines itself rather than through tcs-sim: the switch's
line reaches the ground in its reports as bit 0 of a ``u8``, and the ``u8`` 1 or
0 from the ground is what the lamp's line becomes. ``sudo
../tcs-helpers/bin/mk-kernel-dummies --on-this-host gpio`` makes the chip and
gives it, and its lines' pulls, to the user who ran it; see `Making the Kernel's
Dummy Devices`_.

An HDLC Device
---------------
Keyword ``type hdlc``. **Experimental, not yet supported.** A synchronous
serial line -- bits carried on a clock, framed as HDLC -- which Linux drives as
a network interface rather than as a device file.

.. list-table:: The attributes of an HDLC device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``interface``
     - the interface the card presents: hdlc0
   * - ``standard``
     - v35 | v24 | x21 | x21d -- how the port is wired. Required
   * - ``clock_type``
     - external | internal | tx_internal | tx_from_rx -- whose clock the bits
       are on. Required
   * - ``clock_rate``
     - bits per second. Required where this end generates the clock, and
       refused where the far end does
   * - ``encoding``
     - nrz | nrzi | fm_mark | fm_space | manchester, default nrz
   * - ``frame_check``
     - none | crc16_pr0 | crc16_pr1 | crc16_pr0_ccitt | crc16_pr1_ccitt |
       crc32_pr0_ccitt | crc32_pr1_ccitt, default none
   * - ``loopback``
     - true | false, default false -- for proving a card with no line attached

An ``interface`` and not a ``path``, which is the first thing to know about
this type. Linux calls the mechanism **generic HDLC**: a card presents a
network interface, the terms of the line are set with one ioctl on it, and the
data is frames on that interface. The attributes above are the kernel's own
two structures, from ``linux/hdlc/ioctl.h``: ``standard``, ``clock_type``,
``clock_rate`` and ``loopback`` are the port's wiring, and ``encoding`` and
``frame_check`` are what the bits mean once the port is clocked. The kernel
calls that last one a line's ``parity``; it is a frame check, and this calls
it one.

The rate belongs to whoever generates the clock. With ``internal`` or
``tx_internal`` this end drives it, so ``clock_rate`` is required; with
``external`` or ``tx_from_rx`` the far end drives it, and stating a rate is
refused -- a number this end cannot set is a number it has no business saying.

Both halves are read back after they are set, and a line that reports
something else is refused. A card may take the call and keep less than it was
given, and a line whose frame check is not the one the configuration asked for
is a line checking nothing while the file says it checks every frame.

A frame is its own length, so there is no stream rule: a read hands over one
frame's payload and a write puts one payload into one frame, as on a CAN bus.
An HDLC device may be triggered, both ends being peers on the line.

One interface is one device. A raw HDLC frame carries no address, so there is
nothing to tell two devices on one line apart -- which is what makes this
different from a CAN interface, where the identifier does exactly that.

Bringing the interface up is the platform's business, as it is for a CAN
controller: ``ip link set dev hdlc0 up``, from whatever starts the vehicle.

**The kernel has no dummy device.** Every other experimental type has something
in the kernel to be run against -- ``vcan`` for a CAN bus, ``i2c-stub`` for a
bus device, ``gpio-sim`` for discrete lines, ``iio_dummy`` for a sensor -- and
generic HDLC has none: the line itself needs a card, a ``wanxl``, a
``pci200syn``, a ``pc300too`` or a FarSync. A node that gives ``sim_address``,
a loopback address and port, is reached there over UDP instead under
``simulate: some`` or ``all``, and tcs-sim sends its frames there; one that
does not is hardware, and tcs-sim refuses to simulate it. See `Simulated, Dummy
or Real Devices: simulate`_.

An rpmsg Device
----------------
Keyword ``type rpmsg``. **Experimental, not yet supported.** Software on
another core of the same package -- a real-time core beside the Linux one --
reached over an rpmsg channel, which Linux presents as a character device
carrying whole messages both ways.

.. list-table:: The attributes of an rpmsg device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the channel: /dev/rpmsg0
   * - ``service``
     - the name the remote announced the channel with. Required
   * - ``max_message_bytes``
     - the greatest a message may be, where the transport is not the usual one.
       Default 496, which is what 512-byte buffers leave after the rpmsg header

The service name is required because a node's number is not an identity: it
is assigned as channels announce themselves, so ``/dev/rpmsg0`` is whichever
came first and may be another core's channel after a change in boot order.
tcspecial reads ``/sys/class/rpmsg/<node>/name`` and refuses a node that is
not the channel the file asked for. Where the kernel publishes no name --
and a simulated channel has none to publish -- nothing is refused.

A read hands over one whole message, so there is no stream rule. rpmsg does
not fragment, so a ``read_size`` larger than one message is refused where
the file is read.

An rpmsg device may be triggered: the channel carries both directions, so the
handler writes a request and the remote answers.

The simulator plays the channel with a pseudo-terminal. What a pty is
not is a message boundary -- the rpmsg driver hands over one message per read
where a pty hands over whatever bytes are there -- which shows only where a
device writes faster than the handler reads.

An IIO Device
--------------
Keyword ``type iio``. Supported: its test runs against a kernel whose dummy
sensor has a buffer, which a stock distribution kernel's has not; see
`Supported and experimental interfaces`_. A sensor's buffered samples, read
from a character device: what a thermistor, an accelerometer or an ADC looks
like on Linux.

.. list-table:: The attribute of an IIO device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the buffer: /dev/iio:device0

That is the whole of it: an IIO device has no terms of its own. Which
channels are enabled and how fast the device samples are set through ``sysfs``
by whoever brought the sensor up -- a handler that wrote there would be
reconfiguring a sensor other programs may be reading -- so a device says
neither. It said both once, as ``channels`` and ``sample_rate``, recorded and
never applied; a file that still states one is refused by name and told why.

A read hands over whole sample sets, as many as are ready, so there is no
stream rule: nothing has to say where a read ends.

An IIO device cannot be triggered. A buffer is a stream out of the sensor --
there is nothing on that descriptor to write -- so a file asking for one is
refused, as a datagram device asking for one is.

The simulator plays the buffer with a pseudo-terminal, as it does for a
serial line: the path the handler was told to open leads to it while the
device runs. What it does not simulate is the ``sysfs`` half, the
channels and the buffer -- which the handler does not touch either.

A pty carries the bytes but is not a buffer, and the kernel offers something
that is: ``iio_dummy``, a sensor with no sensor in it, whose buffer a software
trigger fills on a timer. There is no simulator side to that one -- a buffer is
a stream out of the device and an IIO device cannot be triggered, so the dummy
*is* the device and tcspecial reads it, which makes the dummy device more
faithful than the simulated one. tcs-helpers' ``bin/mkiio`` makes one and prints
the node to name in a configuration, and tcs-helpers' ``bin/rmiio`` takes it
away; a host's own sensors sit in the same numbering and are left alone, which
is why the scripts go by name and not by number.

``tcspecial/tests/kernel-dummies.rs`` flies `The iio example`_ on
the dummy, checking that what reaches the ground is the kernel's samples, in
whole sample sets. The dummy has a buffer only where the kernel was built with
``CONFIG_IIO_SIMPLE_DUMMY_BUFFER``, which a stock distribution kernel's is not
-- Ubuntu's is not -- and without one there is no ``/dev/iio:deviceN`` to read;
``sudo ../tcs-helpers/bin/mk-kernel-dummies --on-this-host iio`` says so before
making anything, and the test fails saying so, unless the run leaves IIO out.
That test, passed on a kernel built with the buffer, is what makes the type
supported.

A Serial Device
----------------
Keyword ``type serial``. A line, with terms that say how it is driven. A
device states them beside everything else it states, or takes them from its
``device_groups`` group the way it takes the rest.

.. list-table:: The attributes of a serial device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the serial port
   * - ``datarate``
     - bits per second
   * - ``byte_length``
     - 5 | 6 | 7 | 8
   * - ``stop_bits``
     - 1 | 1.5 | 2
   * - ``parity``
     - none | even | odd | mark | space, default none
   * - ``stream``
     - where a read ends; see below

Start-stop framing, each byte delimited by its own start and stop bits, which
is what ``termios`` drives and what every one of these terms is. A line whose
bits are carried on a clock is not one of these: Linux drives such a line as a
network interface rather than as a device file, and it is an `An HDLC
Device`_ here.

What a line may say is what the Linux driver for one can be told, and nothing
else. ``stop_bits`` is required -- a stop bit is what start-stop framing uses
in place of a clock, so a line without one is not this type -- and a clocked
line's words are refused on it by name.

Two things are worth knowing before setting a parity. A line is read back
after it is set, and a parity the port did not take is an error rather than a
handler quietly checking nothing. And a simulated line is a pseudo-terminal,
which will not take a parity at all -- it rejects ``even`` outright and drops
the others silently -- so a device meant to be run against tcs-sim states
``parity: none``, which is what such a link commonly runs anyway.

**RS-485: a two-wire bus** -- experimental, not yet supported

A start-stop line may be a half-duplex RS-485 bus rather than a point-to-point
RS-232 or RS-422 line. One pair of wires carries several transmitters, so a
transmitter has to stop driving the pair the instant it has finished; the
turnaround is a few bit times, too quick for a program, so Linux does it in
the UART driver and is told through an ioctl.

.. list-table:: The RS-485 attributes of a serial line
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``rs485``
     - true | false, default false -- asynchronous lines only
   * - ``rs485_rts_on_send``
     - true | false -- the level of RTS while sending. Required of a line that
       states rs485: true
   * - ``rs485_delay_before_send``
     - how long to hold the bus before the first bit, as a length of time in
       whole milliseconds: 2 ms. Default none
   * - ``rs485_delay_after_send``
     - and after the last

Which level of RTS drives the transceiver is a property of the board rather
than of the protocol -- the signal commonly reaches the transceiver's enable
pin through an inverter -- so a line that states ``rs485: true`` must state it,
and a line that got it the wrong way round would transmit exactly when it
should be listening. The delays default to nought, which is right where the
transceivers are quick enough, and a delay longer than a second is refused as
microseconds mistaken for milliseconds. Linux holds the delays in whole
milliseconds, so a delay that is not one -- ``500 us``, ``1.5 ms`` -- is
refused rather than rounded: a fraction would be dropped on the way to the
port, and ``500 us`` would be no delay at all.

The turnaround details are refused on a line that does not state
``rs485: true``, and all of it is refused on a synchronous line: the kernel's
RS-485 support is part of its start-stop drivers, where a synchronous line is
driven through generic HDLC instead.

Unlike the synchronous terms above, these are applied rather than recorded,
and the line is read back after being set: a driver that does not support the
mode may take the call and clear the flag, and a line left in
point-to-point mode on a two-wire bus transmits into other transmitters. A
line that will not take what the file asked for is refused rather than
started.

A simulated line is a pseudo-terminal, which has no transceiver and no RTS
and would refuse the mode. On a simulated line tcspecial leaves the
RS-485 terms unapplied, and says so as it starts; tcs-sim, at the far end,
receives and sends the bus's bytes as on any line. So a set that states
``rs485`` runs against tcs-sim as it is, and what goes unexercised is only the
turnaround and its delays, which are the transceiver's. Parity is another
matter: a pseudo-terminal takes no parity but ``none``, so a set meant to be
run against tcs-sim states ``parity: none``.

**Where a read ends**

A line delivers bytes with no frame boundaries of its own, so a node on one
says where one read of it ends. The vehicle holds what has arrived until the
read is done, and the read is then one datum: a whole sentence, a whole
record, never half of one.

.. list-table:: Where a read of a stream ends
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``max_length``
     - the most one read may hold, in bytes; always required, and at most 4096,
       which is the most a datum carries
   * - ``read_timeout``
     - how long after its first byte a read ends with what has arrived, or the
       word none for a read that does not time out
   * - ``terminators``
     - byte sequences that each end a read: a list, each written as a trigger
       is -- '"\\r\\n"', '[03]'
   * - ``length_prefix``
     - what a read's first bytes say its length is: u8 for one byte, u16be or
       u16le for two and u32be or u32le for four, with the more or the less
       significant first

A read ends on whichever comes first: a terminator, which is the read's last
bytes; ``max_length`` bytes; or ``read_timeout``. Whatever arrived after a
terminator is the start of the next read.

A **terminator** is a run of bytes, written in the notation a trigger is --
parts one after another, each a C string in quotes or bytes in brackets: see
`The two types of device`_ -- so a line whose records end in a carriage
return and a line feed says so, and a read ends only when both have arrived,
in that order. A node may give several, as a list, and a read ends where the
first of them to arrive whole ends:

.. code-block:: yaml

   terminators:
     - '"\r\n"'
     - '[03]'

and in XML, one element for each:

.. code-block:: xml

   <terminators>"\r\n"</terminators>
   <terminators>[03]</terminators>

One terminator may be written on its own, ``terminators: '[0A]'``, as a list
of one. Several written as one value with commas between them are refused:
each is an entry of its own. A terminator longer than ``max_length`` is
refused too, since no read could hold it.

A node gives a timeout, terminators, a length prefix, or a timeout beside
either of the others. One that gives none of them is refused, because it
would describe a read with no way to end but filling it -- which is a real
intent, but one a node states by giving ``read_timeout: none``: a fixed
number of bytes at a time.

A **length prefix** is for a device that starts each frame with its length.
The length counts the bytes after the prefix, and the read ends when they
have all arrived; it is delivered whole, prefix and all, as a read ended by a
terminator keeps its terminator. So with ``length_prefix: u8`` the bytes
``03 41 42 43`` are one read of four bytes.

.. code-block:: yaml

   - type serial:
       - manufacturer unknown:
           - part unk-3:
               - device: imu
                 path: /dev/ttyS2
                 datarate: 115200
                 byte_length: 8
                 stop_bits: 1
                 max_length: 260
                 length_prefix: u16be
                 read_timeout: 50 ms

A prefixed line says ``read_timeout`` too, if only as ``none``. A byte lost on
the line puts every later prefix in the wrong place, and nothing in the bytes
says so; the timeout is what ends a frame that never finishes, so that the
next byte is read as a prefix again and the reads come back into step. On a
prefixed line, then, the timeout does not deliver what has arrived: a frame
shorter than its own prefix says is broken, and is let go. Set the timeout
longer than a whole frame takes to arrive. A frame whose prefix gives more
than ``max_length`` holds is let go too, as it arrives, and the frame after it
is read from its own prefix. tcspecial logs a warning for each, naming the
node.

A length prefix and terminators are not given together: a terminator's byte
can appear anywhere in the body of a frame whose length was given, and would
end the read in the middle of it.

A pass never waits on a line, so a timeout is noticed by the first pass after
it: a read that ends by its timeout is late by as much as the interval its
group is read at.

A **stream socket** -- a network node whose protocol is ``tcp`` or
``unix_stream`` -- is a stream of bytes as a line is, so it says where one of
its packets ends by the same attributes, and must: without them a pass would
take whatever bytes happened to be waiting. See `A Network Device`_.

Nothing else has a rule for where a read ends. A master on a bus clocks
exactly as many bytes as it asks for, so a transfer is already bounded; a
datagram -- ``udp``, ``unix_dgram``, ``raw`` -- is already a packet, and a
node on one that gives the attributes is refused.

Framing Nodes
-------------
Many devices frame what they send, so that the reader can tell where one
message ends and the next begins and whether it arrived whole. tcspecial
takes the frames apart, and makes frames of what is sent back, in a vehicle
node that stands between the device and everything that reads it:

``cobs``
    for frames stuffed with Consistent Overhead Byte Stuffing (COBS): every
    zero byte taken out of the message, and the frame ended by a zero.

``length-framed``
    for frames that start with their length, in 1, 2 or 4 bytes, and may end
    with a checksum.

A framing node takes the device's frames at its ``world-in`` and sends what
they held on from its ``world-out``; what arrives at its ``moc-in`` it
frames, and sends to the device from its ``moc-out``. A frame that is not
one -- damaged, cut short, or of another shape -- is dropped, and tcspecial
logs a warning naming the node and what was wrong.

To put one in front of a device:

1. Make the device's line split its reads where the frames end, so that each
   read is one whole frame:

   - for COBS, ``terminators: '[00]'``, the zero that ends each frame, and
     no other terminator;
   - for frames that start with their length, a ``length_prefix`` of the
     same size and byte order, where the length counts every byte after
     itself (see step 2); otherwise give the line ``read_timeout`` alone,
     which splits it where the device pauses between frames.

2. Add the node to the ``vehicle`` section. A ``cobs`` node needs nothing
   but its name. A ``length-framed`` node says how its frames are made:

   .. list-table:: How a length-framed node's frames are made
      :header-rows: 1
      :widths: 25 75

      * - Attribute
        - What it says
      * - ``length_bytes``
        - 1, 2 or 4: how many bytes the length is. Required.
      * - ``byte_order``
        - big or little: which byte of the length and of the checksum comes
          first. Required where either is more than one byte.
      * - ``length_counts``
        - what the length counts: data (the default), the data alone;
          data_and_checksum, every byte after the length; or whole_frame, every
          byte, the length's own included.
      * - ``length_adjust``
        - a whole number added to what the length counts to make the length the
          device writes: 0 by default, -1 for a device whose length is one
          less.
      * - ``checksum``
        - the checksum after the data, by name: any CRC in tcscrc's catalogue,
          by its name or an alias, in any case -- CRC-16/KERMIT, crc-16/ccitt,
          CRC-32 -- or SUM-8, SUM-16 or SUM-32 (the sum of the bytes) or XOR-8
          (their exclusive or). None by default.
      * - ``checksum_covers``
        - what the checksum covers: data (the default), or length_and_data.
      * - ``carries``
        - the type of what the frames hold: bytes by default.

   A device's interface document gives each of these; tcscrc's user guide
   lists the CRCs by name and says how to tell which CRC a device uses from
   its check value.

3. Link the device's ``world-out`` to the node's ``world-in``, and the
   node's ``moc-out`` to the device's ``moc-in``; then link the node's
   ``world-out`` wherever the device's data was to go.

4. Check the configuration: ``tcs-verify <configuration>``. It refuses a
   line that splits the frames anywhere else, naming the device, the node
   and what to change.

A modem whose frames are a two-byte length, most significant byte first,
counting the data and the CRC after it, which is CRC-16/KERMIT:

.. code-block:: yaml

   devices:
     - type serial:
         - manufacturer unknown:
             - part unk-3:
                 - device: modem
                   path: /dev/ttyS2
                   datarate: 115200
                   byte_length: 8
                   stop_bits: 1
                   max_length: 260
                   length_prefix: u16be
                   read_timeout: 50 ms
                   world-out: [frames.modem]
                   moc-in: [frames]
   vehicle:
     - type length-framed:
         - compute: frames
           length_bytes: "2"
           byte_order: big
           length_counts: data_and_checksum
           checksum: CRC-16/KERMIT
           world-in: [modem]
           world-out: [ground]
           moc-out: [modem.frames]

What can go wrong:

- **Every frame is dropped, the warning saying the length is wrong.**
  ``length_counts`` or ``length_adjust`` is not what the device does.
  Compare one frame, as a hex dump, with what the node says the length
  should be.
- **Every frame is dropped, the warning saying the checksum is wrong.** The
  CRC, ``checksum_covers`` or ``byte_order`` is not the device's. Compute the
  checksum of one frame by hand -- tcscrc's Python package does it in a line
  -- for each choice until one matches.
- **The warning says a zero is inside a COBS frame.** The line is not split
  at ``[00]``, or the device does not use COBS.

An I\ :superscript:`2`\ C Device
---------------------------------
Keyword ``type i2c``. A device on a bus, which is why it gives two things to
be found by: the bus and the address on it. Two devices commonly sit on the
same bus and differ only in which device the master addresses.

.. list-table:: The attributes of an I2C device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the bus
   * - ``address``
     - the address of the device on it
   * - ``ten_bit``
     - true | false, ten address bits rather than seven
   * - ``pec``
     - true | false, an SMBus packet error check on each transfer
   * - ``retries``
     - how many times the master tries a transfer
   * - ``timeout``
     - a whole number with a unit: 50 ms, 2 s. Rounded up to a multiple of 10
       ms by the kernel

With seven-bit addressing the usable addresses are 0x08 through 0x77: the
specification reserves 0x00 through 0x07 and 0x78 through 0x7F, so no device
can answer to one of those. With ten-bit addressing the whole range 0x000
through 0x3FF is usable.

There is no parity or byte length. I\ :superscript:`2`\ C fixes the framing at
eight data bits, most significant first, followed by an acknowledge bit.

**Reading a chip register by register.** Most chips on a bus are a set of
registers: the vehicle writes a few of them to set the chip up, then reads
others for each reading. Such a device lists them:

.. list-table:: The registers an I2C device is set up and read with
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``setup``
     - the registers written, in order, each time the device is opened: each {
       register, bytes, value }
   * - ``reads``
     - the registers read, in order, for each reading: each { register, bytes }

A register is ``0x00`` to ``0xFF`` and is 1 to 32 bytes. A ``value`` is a
number, decimal or ``0x`` hexadecimal, and must fit in its bytes. A
device with ``reads`` gives no ``read_size``: its reading is its reads'
bytes, one register after another, each in the order the chip sends it.
A device with neither is read as a stream of bytes, as before.

To read a TI INA226's bus voltage and current, with its calibration set
for a 2 mΩ shunt:

1. Put the device under its maker and part, ``manufacturer ti`` and
   ``part ina226``, so that its registers are checked against the
   chip's.
2. Give it ``setup`` and ``reads``:

   .. code-block:: yaml

      - type i2c:
          - manufacturer ti:
              - part ina226:
                  - device: eps_monitor
                    path: /dev/i2c-1
                    address: "0x40"
                    polling_interval: "1 s"
                    setup:
                      - { register: "0x00", bytes: 2, value: "0x4127" }
                      - { register: "0x05", bytes: 2, value: "0x0A00" }
                    reads:
                      - { register: "0x02", bytes: 2 }
                      - { register: "0x04", bytes: 2 }

   In XML each entry is an element of its own, its fields elements in it:
   ``<reads><register>0x02</register><bytes>2</bytes></reads>``.
3. Check it:

   .. code-block:: console

      $ tcs-verify eps.ytcs

   A register the INA226 does not have, a size that is not its own, or a
   ``setup`` writing one it does not let be written, is named with the
   chip's registers. Nothing printed means it is right.
4. Run it. Each time tcspecial opens the device it writes ``setup`` and
   reads each register back, and a register that does not read back as
   written stops the device, saying which: a chip that is not set up gives
   wrong numbers with nothing to say so. Each reading is then four bytes,
   the bus voltage's two and then the current's, most significant first,
   as the datasheet gives them.

What reaches the device's ``moc-in`` is written to the chip: a register's
number and then its bytes, or the number alone, which the chip takes as a
command.

Such a device cannot be triggered by tcs-sim: the master's own
read is the request, and a second master on the bus cannot see it.

The dummy device for it is the kernel's ``i2c-stub``, an adapter whose chips are
a bank of registers in memory: tcs-sim writes the bank and tcspecial reads it.
The simulator finds that adapter rather than making one -- loading a module
needs root -- and says how to make one if there is none. tcs-helpers'
``bin/mki2c`` makes it. There is a script per type -- tcs-helpers'
``bin/mki2c``, ``bin/mkgpio``, tcs-helpers' ``bin/mkiio`` and ``bin/mkvcan`` --
because a host that needs one commonly does not need the others, and each has an
``rm`` beside it that undoes exactly what it did. Where all of them are wanted,

.. code-block:: console

   $ make mkstubs

runs ``sudo ../tcs-helpers/bin/mk-kernel-dummies --on-this-host all``, and
``make rmstubs`` runs ``sudo ../tcs-helpers/bin/rm-kernel-dummies
--on-this-host``, which undoes them all: the stub module unloaded, and the
simulated chip and dummy sensor this tree made taken down while another
program's is left alone. It prints the bus to name in a configuration, which is
numbered as adapters appear and so is not the same from one run to the next. The
stub's chips are fixed when the module is loaded, which is why their addresses
are the script's arguments rather than something a configuration can choose
afterwards: ``../tcs-helpers/bin/mki2c --on-this-host 0x50 0x51`` reloads it
with chips there, up to ten of them. Given none, it makes the thermostat's two,
at ``0x48`` and ``0x49``.

A SPI Device
-------------
Keyword ``type spi``. A peripheral on a clocked, full-duplex link.

.. list-table:: The attributes of a SPI device
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``path``
     - the device node, which names the bus and the chip select together
   * - ``max_speed``
     - the greatest clock rate the peripheral accepts, in Hz
   * - ``spi_mode``
     - 0 | 1 | 2 | 3, the clock polarity and phase. Named for the bus, because
       ``mode`` on its own says nothing about which of a device's modes is
       meant
   * - ``bits_per_word``
     - commonly 8, though a controller may support other widths
   * - ``bit_order``
     - msb | lsb
   * - ``cs_active``
     - low | high

The mode must match the peripheral; a mismatch fails the way a wrong data rate
fails on a serial line.

There is no parity and there are no stop bits. SPI is clocked and full duplex,
and a transfer is delimited by the chip select rather than by framing bits.

Temperature Sensors on a Thermal Mass
-------------------------------------
Keywords ``type i2c_tmass`` and ``type spi_tmass``. A temperature sensor
fixed to a thermal mass: on an I2C bus, or a SPI peripheral. In flight each
is the device on its bus, and says what an ``i2c`` or a ``spi`` node says,
read the same way; what the type adds is what it is, and one attribute:

.. list-table:: The attribute a sensor on a thermal mass adds
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``sim_address``
     - a loopback address and port: 127.0.0.1:5201. Under simulate: some or all
       tcspecial reaches the sensor there over UDP instead of opening its bus,
       and tcs-sim answers with the temperature of the thermal mass the
       simulator file joins it to; under none, the flight setting, the bus is
       opened

In the simulator file each is listed under its own type and joined to the
thermal mass's ``temperature`` by ``connects``:

.. code-block:: yaml

   devices:
     - type i2c_tmass:
         - manufacturer unknown:
             - part unk-2:
                 - device: temp_1
                   address: "0x48"
                   path: "/dev/i2c-1"
                   polling_interval: "1 s"
                   read_size: "2"
                   sim_address: "127.0.0.1:5201"

A build has each as a Cargo feature of its own, which brings in its bus's:
``--features i2c_tmass`` builds the I2C bus with it.

Making the Kernel's Dummy Devices
---------------------------------
The CAN, GPIO and IIO types are supported because each is flown against the
kernel's dummy device for it: a virtual CAN bus, ``vcan0``, a chip of
``gpio-sim`` with eight lines, and a sensor of ``iio_dummy`` whose buffer an
``hrtimer`` trigger fills a hundred times a second, where the kernel's
``iio_dummy`` has a buffer. Making any of them needs root, so the scripts
that do are kept apart,
in tcs-helpers' ``bin/``, and run as root only where asked.

The scripts are never installed or packaged, and are run from the tcs-helpers
checkout beside this one. Each refuses to run while anyone but you can read,
write or run any of them, which a fresh checkout allows, so make them yours
alone once, from the tcspecial checkout:

.. code-block:: console

   $ (cd ../tcs-helpers/bin && chmod go= mk-kernel-dummies \
         rm-kernel-dummies kernel-dummies-guard mkgpio mki2c mkiio \
         mkphc mkuinput mkusb mkv4l2 mkvcan phc-rule rmgpio rmi2c \
         rmiio rmphc rmuinput rmusb rmv4l2 rmvcan uinput-rule usb-rule \
         v4l2-rule)

They are in tcs-helpers 0.25.0 and later; with an older checkout, ``chmod``
says it cannot find them, and ``git pull`` there brings them.

Running the Tests on Dummy Devices
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
This is needed only to run the tests that fly tcspecial on the kernel's
dummy devices, ``make kernel-dummies-test``. Building tcspecial, ``make
test``, ``make check`` and flying the examples need none of it, and a plain
``cargo test`` leaves these tests out, as ignored, since their devices need
root to make.

The tests make their devices in a throwaway virtual machine, never on this
one, so nothing asks for a password or changes this machine. The virtual
machine boots a kernel of our own: a recent long-term kernel from
kernel.org, 6.18, built with what the tests need, among it the IIO dummy's
buffer, which stock distribution kernels leave out. It is built once, as
you, in ``~/.cache/tcspecial/kernel-dummies``, in a directory named for
what it was built from, such as
``linux-6.18.67-dummy-devices-3f9a0c1b7e24``: the kernel's version, the
phrase on the ``# Cache phrase:`` line of
``tests/kernel-dummies/kernel.config``, and a digest of that file and the
script that builds it. A change to either builds a new kernel in a
directory of its own, and the old one stays until you remove it; each
takes a few gigabytes.

1. Install what this needs: virtme-ng, which boots a kernel in a virtual
   machine that sees this machine's files read-only; QEMU, which it runs;
   and what building a kernel needs. ``make install-tools`` installs them
   only where you have chosen to run these tests (see `The Setting for the
   Tests on Dummy Devices`_). To install them now, with what else
   tcspecial needs, whatever the setting says:

   .. code-block:: console

      $ make install-tools KERNEL_DUMMIES=on

   or install them alone, on a 64-bit Intel or AMD machine:

   .. code-block:: console

      $ sudo apt install virtme-ng qemu-system-x86 \
            flex bison bc libelf-dev libssl-dev               # Debian, Ubuntu
      $ sudo dnf install virtme-ng qemu-system-x86 \
            flex bison bc elfutils-libelf-devel openssl-devel # Fedora

   On a 64-bit Arm machine, QEMU is ``qemu-system-arm`` on Debian and
   Ubuntu, and ``qemu-system-aarch64`` on Fedora.

2. Be able to open ``/dev/kvm``, without which the virtual machine is too
   slow. Logged in at the machine's own screen you can already; check with
   ``test -r /dev/kvm -a -w /dev/kvm && echo yes``. Where you cannot,
   ``ls -l /dev/kvm`` names its group, usually ``kvm``; join it, and log in
   again:

   .. code-block:: console

      $ sudo usermod -aG kvm $USER

3. Run the tests:

   .. code-block:: console

      $ make kernel-dummies-test

   The first time, it fetches the kernel's source, about 150 MB, checks it
   against the SHA-256 the Makefile pins, and builds it, which takes some
   minutes and a few gigabytes; ``make kernel-dummies-kernel`` does that
   step alone. Then it builds the tests, boots the virtual machine, makes
   there every dummy device the kernel can, as the virtual machine's root,
   runs the tests as you, and removes the devices. The last lines say which
   tests passed. A test whose device could not be made fails, naming the
   device and why.

4. To leave a kind out -- one the kernel cannot make -- name it, and its
   test passes, saying it was left out:

   .. code-block:: console

      $ make kernel-dummies-test LEFT_OUT=iio

   ``LEFT_OUT`` takes a comma-separated list: ``can``, ``gpio``, ``i2c``,
   ``iio``.

To boot this machine's own kernel instead, and build none, give
``KERNEL=host``. A stock distribution kernel has no IIO dummy buffer, so
give ``LEFT_OUT=iio`` with it. On Ubuntu, virtme-ng must also be let read
the kernel's image, ``/boot/vmlinuz-VERSION``, which Ubuntu installs
readable by root alone to keep it from an unprivileged attacker; the same
image is in Ubuntu's archive for anyone to download, so making it readable
gives little away. For the kernel running now, in a way that lasts through
its package's upgrades:

.. code-block:: console

   $ sudo dpkg-statoverride --update --add root root 0644 \
         /boot/vmlinuz-$(uname -r)
   $ make kernel-dummies-test KERNEL=host LEFT_OUT=iio

For every kernel installed from then on, a hook the kernel's packages run
as each is installed does the same:

.. code-block:: console

   $ printf '#!/bin/sh\nchmod 0644 "/boot/vmlinuz-$1"\n' |
         sudo tee /etc/kernel/postinst.d/zz-vmlinuz-readable
   $ sudo chmod 0755 /etc/kernel/postinst.d/zz-vmlinuz-readable

``make kernel-dummies-test KERNEL=host`` checks first, and says what to run
where the image cannot be read. Fedora's images are readable already.

The Setting for the Tests on Dummy Devices
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

Whether you will run the tests on dummy devices is kept in one file, for
every checkout of tcspecial you have:

.. code-block:: text

   ~/.tcs/tcspecial/settings.yaml

It holds one line for this, ``kernel-dummies:``, followed by one of:

.. table:: The values of kernel-dummies

   +---------+----------------------------------------------------------+
   | Value   | What it means                                            |
   +=========+==========================================================+
   | ``ask`` | Ask each time, saying what a dummy device is, and that   |
   |         | only these tests need one. The default, and what a       |
   |         | missing file or line means.                              |
   +---------+----------------------------------------------------------+
   | ``on``  | You will run them: ``make install-tools`` installs what  |
   |         | they need.                                               |
   +---------+----------------------------------------------------------+
   | ``off`` | You will not: ``make install-tools`` leaves out what     |
   |         | they need.                                               |
   +---------+----------------------------------------------------------+

When asked, answer ``on`` or ``off``, which is kept in the file, so that you
are not asked again; or ``ask``, which leaves the file as it is and skips
them this time. Where there is no one to ask, as in CI or a container, they
are skipped, and that is said. To change your mind, edit the file, or remove
it to be asked again. Anything in it other than ``ask``, ``on`` or ``off``
is refused, naming the file.

For one run, whatever the file says, give ``KERNEL_DUMMIES=on`` or
``KERNEL_DUMMIES=off`` to ``make``; the file is left as it is.

To install what the tests need later, after skipping it, run:

.. code-block:: console

   $ make install-tools KERNEL_DUMMIES=on

or set ``kernel-dummies: on`` in the file and run ``make install-tools``
again. ``bin/install-tools --kernel-dummies`` does the same as the first.

Making Them on This Machine
^^^^^^^^^^^^^^^^^^^^^^^^^^^
To fly the ``can``, ``gpio``, ``i2c``, ``iio`` or ``battery`` example on your
desk, make
the devices here, giving ``--on-this-host`` first, which the scripts refuse to
run on a machine that is not a virtual machine without; sudo asks for your
password:

.. code-block:: console

   $ sudo ../tcs-helpers/bin/mk-kernel-dummies --on-this-host

With no other arguments it makes the CAN bus, the GPIO chip and the I\
:superscript:`2`\ C stub bus, and gives you ``/dev/uinput``, which tcs-sim
makes an input device's dummy device through; named types -- ``can``,
``gpio``, ``i2c``, ``iio`` and ``uinput`` -- are made alone, so ``sudo
../tcs-helpers/bin/mk-kernel-dummies --on-this-host iio`` makes the IIO
sensor; and ``all`` makes every one the kernel can. It checks that the kernel
has every module the types asked for need -- ``vcan`` and ``can-raw``;
``gpio-sim``; ``i2c-dev`` and ``i2c-stub``; ``industrialio-configfs``,
``iio-trig-hrtimer`` and an ``iio_dummy`` with its buffer; ``uinput``. Where
types are named it refuses, making nothing, if it lacks one, naming the type
and what is missing; under ``all`` it says which types it cannot make and
makes the rest. It runs tcs-helpers' ``bin/mkvcan``, ``bin/mkgpio``,
``bin/mki2c``, ``bin/mkiio`` and ``bin/mkuinput``, which give what they make
-- the chip and its lines' pulls, the sensor's buffer -- to the user who ran
sudo, since the kernel makes them root's and the examples are run as the
user; a raw CAN socket is anyone's to open, so the bus needs nothing. The GPIO
chip and the sensor are numbered as devices appear, and the scripts print the
numbers they got. ``make simulated-devices-test`` uses the same bus and chip,
so it and an example on them are not run at once.

``sudo ../tcs-helpers/bin/rm-kernel-dummies --on-this-host`` takes away
whichever were made, or only the types named. One that fails to go does not
stop the others: what it said is shown, it is named at the end, and the script
exits with a failure. Nothing either does survives a reboot, so the first is
run again after one.

What the Configuration Will Not Let Pass
----------------------------------------
These mistakes are refused rather than ignored, because each of them
otherwise produces a device that looks configured and is not:

* A **repeated name**. A name picks out one device: tcspecial keeps its
  handlers by name, so a repeat has one silently replace the other, and a
  simulator configuration is joined to the devices by name, so it would drive
  two devices from one entry. The rule reaches no further than the file --
  two sets may name their devices and their groups alike, and the shipped
  examples do.
* An **attribute of another type** -- a device-file node stating
  ``address`` or ``protocol``, or a network device stating ``path``. Each
  type is located by its own attributes, and the refusal says which:
  ``"random-device" is a device-file node, so protocol does not locate it:
  it is located by path``.
* A **host and a port written apart** -- ``address: 127.0.0.1`` and
  ``port: 5000`` on a network device or a gateway node, as a file did
  before the two were one attribute. The ``port`` is refused, by line, and
  told to write ``address: "127.0.0.1:5000"``; ``tools/convert-format.py``
  rewrites a file so. A simulator file's ``own_port`` is refused the same
  way, folded into ``own_address``.
* A **term of a link on a type that is not on one**: a ``datarate`` or a
  ``spi_mode`` or a set of ``lines`` on a network or device-file node. Each
  type
  that *is* on a link refuses what belongs to another type as its own terms are
  read, and those two types have no terms of their own to read -- so a term
  written on one of them used to be taken in and dropped, which is a device
  that looks configured and is not. A network device's ``protocol`` is its
  own type's and is not a term of somebody else's link.
* A **word that is not an attribute**. A misspelled ``read_size`` is a
  device read in pieces nobody chose, and ignoring the word says nothing
  about it. A word written with hyphens where the attribute has underscores,
  or the other way round, is told its one spelling: ``read-size`` is answered
  *it is spelled read_size*. A word the configuration used to have and no
  longer does, such as ``packet_size`` or ``packet_interval`` on a device,
  is refused the same way: nothing reads it now, and a file that states it
  has said something about the device that nothing would act on.
* A **misspelled section**, for the same reason: ``device`` is not
  ``devices``, and a file whose only section is misspelled describes no
  devices at all.
* **Two clocks on one device**. A device in a group is read when its group
  is, so one that states a ``polling_interval`` as well has said two rates.
  Either guess would run something nobody asked for, and the refusal says
  which rate the device has: ``"both" states polling_interval and is in group
  "temps", which says when it is read``.
* **A number a value could not carry**. An ``offset`` on a conversion is a
  number in the conversion's unit, and a ``setpoint`` or a ``half_band`` on a
  thermostat one in the unit of what the thermostat reads; a value carries
  what its unit's step allows, 2147.483647 K either way for a temperature. A
  setpoint of 3000 K is a thermostat whose readings can never reach it, so the
  heaters would be driven on and held there for the whole flight; an offset
  outside the range is every reading of that part outside it. A ``scale`` is
  not held to this -- it is units per count, not a value, and what it may be
  depends on counts no file states.
* **A link whose two ends carry different types**. Every terminal of a node
  carries one type -- one of ``tcsprotocol/xtce/types.xtce``'s, ``u8`` to
  ``i64``, ``boolean``, a value type such as ``kelvin`` or
  ``metre_per_second``, ``string`` or ``bytes``, or a structure of them --
  and a link is refused unless the types at its two ends are the same.
  ``to_kelvin`` sends ``kelvin``; ``to_value`` and ``process`` send their
  ``type-out``; a ``vote`` takes and sends what it ``carries``; a
  ``thermostat`` takes its ``type-in`` and sends its ``type-out``; a
  ``rectangular_wave`` takes nothing and sends its ``type-out``; a
  conversion takes the whole number its ``type-in`` names; a device sends
  its ``world-out-type`` and is driven with its ``moc-in-type``, ``bytes``
  where it states neither; and a set of GPIO lines carries the narrowest
  unsigned whole number with a bit per line. Nothing is worked out from what
  feeds a node, so a vote over a temperature and a voltage is refused at the
  link that brings the voltage, naming both types. A null node, a log and a
  gateway node take any type. See "Typed links" in the design.
* **Two nodes wanting the same thing**. Two at one address cannot both be
  started; two on one device file, serial line or SPI peripheral is worse,
  each taking part of the one stream and reporting it as though it were the
  whole. Every node that is opened is compared with every other -- the
  devices and the gateway node -- since a port is a port whatever claims it,
  and ``localhost``, ``127.0.0.1`` and ``::1`` count as one host. A Unix
  socket collides by its path, its port meaning nothing, and so does a device
  file opened twice. The exceptions are the things that are shared by design:
  several devices on one I\ :superscript:`2`\ C bus is what a bus is for, so
  what is claimed there is the bus and the address together; a CAN interface
  is shared and an identifier on it is not; and a GPIO chip is shared while a
  line of it is claimed, the kernel giving a line to one request at a time.
  The node named is the one whose claim came second, the first being the one
  that stands. An app node is not compared, having no interface to claim: it
  is reached by running the program it names.

The rule is over the nodes a file produced rather than the words that
produced them, so it applies to every type of device alike.

An Example
----------
This is the thermostat example as it would be aboard, without its
``tcspecial`` section: three sensors of one place, two on an I\ :superscript:`2`\ C
bus and one on SPI, read together as a group, and two sets of heater lines
driven by what the vehicle decides. It is ``tests/manual/thermostat.ytcs``;
the shipped ``examples/thermostat`` has sensors in the same places, named
as the parts they are, which on a desk
tcs-sim plays on the kernel's dummy I\ :superscript:`2`\ C bus and, for
``temp_3``, over UDP (see `The thermostat example`_). Each device is named for what it is,
which is what a panel in the MOC shows.

.. code-block:: yaml

   device_groups:
     - name: "zone_temps"
       polling_interval: "100 ms"

   devices:
     - type gpio_out:
         - manufacturer unknown:
             - part unk-1:
                 - device: heaters_1
                   lines: "3,4,5"
                   path: "/dev/gpiochip0"
                   moc-in: [thermostat]
             - part unk-4:

                 - device: heaters_2
                   lines: "6,7,8"
                   path: "/dev/gpiochip0"
                   moc-in: [thermostat]

     - type i2c:
         - manufacturer unknown:
             - part unk-2:
                 - device: temp_1
                   address: "0x48"
                   group: "zone_temps"
                   path: "/dev/i2c-1"
                   read_size: "2"
                   world-out-type: "i16"
                   world-out:
                     - temp1.temp_1
             - part unk-5:

                 - device: temp_2
                   address: "0x49"
                   group: "zone_temps"
                   path: "/dev/i2c-1"
                   read_size: "2"
                   world-out-type: "i16"
                   world-out:
                     - temp2.temp_2

     - type spi:
         - manufacturer unknown:
             - part unk-6:
                 - device: temp_3
                   format: "u24_be"
                   group: "zone_temps"
                   max_speed: "1000000"
                   path: "/dev/spidev0.0"
                   read_size: "3"
                   spi_mode: "0"
                   world-out-type: "u32"
                   world-out:
                     - temp3.temp_3

The same configuration in the other spelling is
``tests/manual/thermostat.xtcs``, which a test holds to saying the same
thing. What the nodes above feed -- the conversions, the vote and the
thermostat -- is in the ``vehicle`` section; see `The thermostat example`_.

Not Yet Read
------------
These have been described for this project and are not yet accepted by any
parser. A file giving one is refused rather than quietly running without it.

.. list-table:: Attributes not yet read
   :header-rows: 1
   :widths: 25 75

   * - Attribute
     - What it says
   * - ``max_interbyte_interval``
     - a read ended by a gap between bytes
   * - ``bidirectional``
     - whether a handler carries data both ways; every handler does at present

Starting and stopping a device
===============================
In tcs-moc each panel has a button per command: ``Enable`` sends
``START_NODE`` and ``Disable`` sends ``STOP_NODE``. Both are pressable
whatever the node is doing -- tcspecial takes a ``START_NODE`` for one already
running and a ``STOP_NODE`` for one already stopped without harm -- and the
status beside the name says which of the two has taken effect.

In tcs-sim a device that is sending offers ``Disable``, which stops it, and
one that is not offers ``Enable``, which starts it: one button, labelled with
what pressing it will do, since a simulated device is either sending or not
and there is nothing else to ask of it. The words are tcs-moc's, so that a
device disabled in one window is disabled in the other rather than silent in
one and disabled in the other; they were the device's own, ``Send`` and
``Silent``, which left the reader of two windows translating.

A device starts disabled in tcs-sim, as though nobody had pressed
``Enable``, unless the simulator configuration says ``enable: true`` for it
(``<enable value="true"/>`` in XML), in its own entry or its group's, a
device's own overriding its group's; or unless tcs-sim is given
``--sending``, which starts every device whatever the file says. The two
add up: a device starts enabled if either asks, and ``enable: false`` does
not hold one back from ``--sending``. Either way it is started as a press of
``Enable`` would start it, so a device whose sizes cannot be sent stays
disabled, and its panel says why. tcspecial never reads the simulator
configuration, so ``enable`` says nothing about what a configuration that
flies does.

A heater, or any part the vehicle drives, sends nothing, so in tcs-sim the
same button is its power. Disabled -- as every device starts, unless the
simulator configuration's ``enable`` or tcs-sim's ``--sending`` says
otherwise -- it is unpowered, or failed, and stays off whatever
the vehicle, or a thermostat tcs-sim plays, decides: it gives the
simulated world no heat. What it is sent meanwhile is kept, the latest
replacing the one before, and ``Enable`` applies that latest at once, since
the vehicle sends a decision only when it changes. Nothing aboard changes:
the ground sees a disabled heater only through the temperature.

tcs-moc had one button that way too. It said ``Receive`` or ``Discard``
according to the status, which meant a press could not be made until the
handler was in the state that offered it -- and when a panel looks wrong,
what the spacecraft says to the command is the thing worth finding out.

Seeing what was read
====================
Each device's panel has a ``Configuration`` button for it, in both windows
and spelled the same way in each. It shows every
parameter read for that device: what the tcspecial configuration said about
the device and how it is reached, and what the simulator configuration said
about how tcs-sim simulates it, each under the name of the file it came
from.

It shows nothing but what the files said. What a device has actually done is
on the panel itself, and only the attributes of that device's own type appear
-- a device has no protocol and a bus no port -- along with only the faults
that were asked for. Where a file stated nothing, the line says what the
program will use instead rather than passing it off as a statement: a handler
with no OC address is shown as one that cannot be started.

In tcs-moc the simulator half is shown when that file can be read. The MOC
simulates nothing, so a simulator configuration that is missing or written for
different devices costs it that half and nothing else; the panel says so in
place of the settings.

The shipped examples
====================
What is shipped is the examples, under ``examples``, and one fixture:
``tests/manual/thermostat.ytcs``, which the programs fall back to when nothing
names a file. Each example is a configuration in both spellings -- ``.ytcs``
and ``.xtcs``, which a test holds to describing the same thing -- and the
simulator file beside it, which is YAML alone. The YAML is the one to read: it
carries the comments. See `The Examples`_, which says what each one is for.

Which spelling a run reads is the last letter of the MOC's target, ``runmocy``
or ``runmocx``; every other target takes the file named in
``TCSPECIAL_CONFIG_FILE``.

The Examples
============
The ``examples`` directory holds one directory per example, each a
configuration in both formats -- ``<name>.ytcs`` and ``<name>.xtcs``, which a
test holds to describing the same configuration -- and the simulator
configuration beside it, ``<name>-sim.yaml``. Every example is checked by
``tcs-verify`` on every test run and must pass with no errors and no warnings,
so an example is always a configuration that can be copied.

Each example's own hosts
------------------------
Every example runs on loopback, ``127.0.0.0/8``, which Linux answers on at
every one of its addresses with nothing set up: no interface to add, no root,
no script to run first. Each example has a pair of hosts there of its own, so
that two examples can run at once -- but for those below that cannot -- and
so that a capture or a log says at a glance which end a datagram came from:

* the MOC software -- tcs-moc, a ground station in Python or Rust, Yamcs --
  is on an **odd** host;
* the vehicle -- tcspecial, and tcs-sim standing in for its devices -- is on
  the **even** host after it.

Pair *k* is ``127.0.0.``\ *2k-1* for the MOC and ``127.0.0.``\ *2k* for the
vehicle. A configuration says which end each address is, as `Where the links
are`_ does: ``beacon.recv``, ``tcs_cmd.send``, ``device_command.source_base``,
``device_telemetry.dest_base``, ``ground_base`` and ``bridge_base`` are the
MOC's, and the rest -- a gateway node's ``address``, a device's ``address``
and ``sim_address``, tcs-sim's ``ready``, an SBN peer but cFS's, below -- the
vehicle's. What tcspecial binds -- ``beacon.send``, ``tcs_cmd.recv``,
``device_command.dest_base``, ``device_telemetry.source_base``, ``sbn.local``
-- is the vehicle's host too, never ``0.0.0.0``: a socket bound to every
address holds its port on every host, so two examples that both bound
``0.0.0.0:4000`` would clash whatever hosts they had, and Linux will not bind
``127.0.0.4:4000`` while another program holds ``0.0.0.0:4000``.

Sockets are not all two tcspecials can share, so each example also logs in a
directory of its own, ``/tmp/telemetry/``\ *example*, such as
``/tmp/telemetry/minimal``, which ``tcsx`` makes afresh before it runs the
example, leaving the others' alone, and keeps a state file of its own. A test
run holds the examples to this as `tcs-conflict <tcs-conflict.html>`__ would:
no two share a socket, a port reached as a base plus a node id included, a
log directory or a state file. Examples meant to share -- the stages of
`Building a Vehicle <building-a-vehicle.html>`__, which log in
``/tmp/telemetry/building-a-vehicle``, ``lander-a`` and ``lander-b``, and the
two thermostats -- are each one vehicle, and run one at a time. A device under
``/dev`` is left out: the examples are written for one board, a desk simulates
every device they name, and two of them are never flown on one board.

.. list-table:: The examples' hosts, by pair
   :header-rows: 1
   :widths: 8 18 18 56

   * - pair
     - MOC
     - vehicle
     - example
   * - 1
     - ``127.0.0.1``
     - ``127.0.0.2``
     - ``ping-yamcs``, and the MOC host of every example commanded through
       Yamcs
   * - 2
     - ``127.0.0.3``
     - ``127.0.0.4``
     - ``thermostat`` and ``thermostat-common``; ``thermostat-yamcs`` has
       this vehicle with the MOC at ``127.0.0.1``
   * - 3
     - ``127.0.0.5``
     - ``127.0.0.6``
     - ``battery``
   * - 4
     - ``127.0.0.7``
     - ``127.0.0.8``
     - ``beacon``
   * - 5
     - ``127.0.0.9``
     - ``127.0.0.10``
     - ``can``
   * - 6
     - ``127.0.0.11``
     - ``127.0.0.12``
     - ``cfs``; the cFS side, a part of the vehicle, at ``127.0.0.1``, as
       its SBN table, ``cfs/defs/apps/sbn/fsw/tables/sbn_conf_tbl.c``,
       says
   * - 7
     - ``127.0.0.13``
     - ``127.0.0.14``
     - ``consolidator``
   * - 8
     - ``127.0.0.15``
     - ``127.0.0.16``
     - ``descent``
   * - 9
     - ``127.0.0.17``
     - ``127.0.0.18``
     - ``fprime``
   * - 10
     - ``127.0.0.19``
     - ``127.0.0.20``
     - ``gpio``
   * - 11
     - ``127.0.0.21``
     - ``127.0.0.22``
     - ``iio``
   * - 12
     - ``127.0.0.23``
     - ``127.0.0.24``
     - ``lander-a``, ``lander-b`` and ``lander-common``, both tcspecials on
       the one vehicle host; the MOC at ``127.0.0.1``
   * - 13
     - ``127.0.0.25``
     - ``127.0.0.26``
     - ``memusage``; the MOC at ``127.0.0.1``
   * - 14
     - ``127.0.0.27``
     - ``127.0.0.28``
     - ``minimal``
   * - 15
     - ``127.0.0.29``
     - ``127.0.0.30``
     - ``ping``
   * - 16
     - ``127.0.0.31``
     - ``127.0.0.32``
     - ``simple-app``
   * - 17
     - ``127.0.0.33``
     - ``127.0.0.34``
     - ``tees``
   * - 18
     - ``127.0.0.35``
     - ``127.0.0.36``
     - every stage of `Building a Vehicle <building-a-vehicle.html>`__;
       ``stage-10-yamcs`` has this vehicle with the MOC at ``127.0.0.1``
   * - 19
     - ``127.0.0.37``
     - ``127.0.0.38``
     - ``example.ytcs``, at the top of the checkout
   * - 21
     - ``127.0.0.41``
     - ``127.0.0.42``
     - ``orbit``
   * - 22
     - ``127.0.0.43``
     - ``127.0.0.44``
     - ``wave``

A new example takes the next pair: 23 on, since 20 -- ``127.0.0.39`` and
``127.0.0.40`` -- is taken by a demonstration kept elsewhere.

Yamcs is why the MOC has the odd hosts. Its UDP command link sends from a
socket it never binds, which Linux gives the source address ``127.0.0.1`` on
loopback, and tcspecial refuses a command that does not come from the host
its ``tcs_cmd.send`` names. So every example commanded through Yamcs has
``127.0.0.1`` as its MOC host, shared with the others, and a vehicle host of
its own. Two of them cannot run at once in any case, since each starts a Yamcs
at the same web port. Every other ground station binds the address its
configuration gives it, and so has a host of its own.

cFS's SBN is the same on the vehicle's side. Its UDP module binds every
address, and so sends from ``127.0.0.1`` whatever its table says, and
tcspecial takes nothing on the bus that does not come from its ``sbn.peer``.
So in the ``cfs`` example, and in ``stage-10-cfs``, the cFS flight computer's
``sbn.peer`` is ``127.0.0.1:2234``, though it is a part of the vehicle;
tcspecial's own end, ``sbn.local``, is on the vehicle's host. The SBN table
of the cFS build, which names both, names the ``cfs`` example's.

The configurations under ``tests/`` are fixtures, not examples, and are not
numbered. Loopback goes no further than its machine or its container, as
``127.0.0.1`` alone did; on macOS only ``127.0.0.1`` answers until each other
host is added to ``lo0`` as an alias.

Every node has a *node id*: its position among the names of all the
configuration's nodes, sorted, counting from nought -- whatever section or
type each is written under, and across the top file and the files it
includes. Where a node is written in a file makes no difference to it. The
ids say which port each node's data reaches the ground on.

A gateway node is the ground's end of the vehicle's data. tcspecial sends what
each node drawn into a gateway node produces as UDP datagrams to the address in
the gateway node's ``ground_base``, at its port plus the source node's device
id, so each source arrives on a port of its own. Ground software does not open
those ports itself: it gets the data from the gateway node with a function call,
``tcsmoc::gateway::GatewayReceiver::receive``, which works the ports out
from the same configuration and says which node each datum came from. A loop
that does not keep each datum takes it with ``GatewayReceiver::receive_into``,
into a buffer of ``tcsmoc::gateway::DATUM_BYTES`` it made before it started,
and allocates nothing. What it does with the data then -- process it, display
it, log it -- is its own business. A consolidator's datum is handed out
whole, named by the consolidator, as any node's is, once the receive has
checked it is one the consolidator's layout can have made; a station that
wants each input's value takes it apart with
``tcsprotocol::consolidation::Layout::unpack``, by the same configuration,
or from C and C++ with libtcsmoc-c's ``tcs_consolidation_unpack``, and
writes it as text, ``input=value`` as ``defaults`` writes a default, with
``Layout::write_text`` or ``tcs_consolidation_text``.
A gateway node that the ground sends commands
or other data through also states the ``address`` tcspecial binds to receive
them, its host and port together, as ``127.0.0.1:5000``.

tcs-moc runs a configuration as a ground station for that data: one panel per
source, filled through ``tcsmoc::gateway``, with tcspecial started on the
same file and tcs-sim where the simulator file simulates anything. Both it and
tcspecial digest the configuration files they read, and tcspecial sends its
digest in every beacon. If tcspecial's digest is not the one tcs-moc computed --
the vehicle is serving a different configuration, so its sources may not send
where the panels say -- tcs-moc says so and asks whether to continue anyway, in
front of its panels, which are greyed and take no presses until it is answered;
Quit stops tcspecial and tcs-sim and exits.

It also commands the vehicle, on the two links the ``tcspecial`` section states.
Connect brings the link up and sends a ``CONNECT``, which is how the two ends
compare what they read and how they are *matched*: see `Matching the
configurations <tcs-moc.html#matching-the-configurations>`__. Until they are,
tcspecial sends nothing down but its beacons and its answers, and tcs-moc sends
nothing but ``CONNECT``, ``ARM Restart`` and ``Initiate restart``. Ping says the
link reaches the vehicle, which is a different fact from the beacon's. Each
panel's Enable and Disable start and stop that panel's node -- any node, so a
computation and a log are each something to stop as much as a sensor is -- and a
Disable is answered once the node has stopped and given up what it held, so its
device, bus address or socket is free.

Each panel's Configuration popup says what the configuration lets the ground
set on that node, with a field to set it with: the attribute comes filled in
from the binding, so the ordinary case of one binding needs nothing typed but
the value. A node no binding names says so rather than offering a field.

Query, on the Command menu, asks every node what it has moved. Each panel
then says whether its node is running -- which is what the query is for, and
the one thing the panels cannot know from what arrives -- and the counts go
in that panel's Configuration popup beside the rest of what is known about
it: bytes taken and given, the reads and deliveries behind them, the
failures, the triggers sent, the deliveries dropped because the node was
stopped, and when it last moved anything. They are what the node has moved
since the vehicle started, not since it was last enabled, so a device
stopped and started again has moved what it moved before.

A command names a node by the node id its panel shows, which is the node's
position among the names of the configuration's nodes. That is why nothing is
sent until ``CONNECT`` has agreed: the same id means a different node in a
different configuration, and a command sent under that misunderstanding would
stop something nobody chose. Until then, and for a vehicle whose answer
disagreed, the controls say so rather than sending.

A device that nothing in the configuration touches -- no line to it or from
it, and no command binding naming it -- reports over the ``tcspecial``
section's ``device_telemetry`` instead, from ``source_base`` plus its device
id to ``dest_base`` plus the same id. A node with lines goes where its lines
say and nowhere else.

In the diagrams, blue lines carry data toward the ground and orange lines
carry it toward the vehicle; a dotted orange line is a command binding; a
dashed blue line is a device's ``device_telemetry`` link; and a heavy grey
arrow is the function call that gets data from a gateway node. The dashed box
in the middle of each diagram is what runs inside tcspecial, and the one on
the right is the ground.

``make help`` in the ``examples`` directory lists the targets that run them.

The minimal example
-------------------
.. figure:: ../examples/minimal/minimal.svg
   :alt: The minimal example: one UDP device, sensor, whose readings
         go to the ground through ground, a radio gateway node.
   :width: 100%

   ``examples/minimal``: one device, and its telemetry going to the ground
   through a gateway.

Its configuration, printed by tcs-cfge:
`minimal.pdf <../examples/minimal/minimal.pdf>`__.

The smallest configuration that does something. It has one device,
``sensor``, a UDP socket at ``127.0.0.28:5001``, and one gateway, ``ground``, a
``gateway_radio`` node. tcspecial binds the sensor's address and reads
whatever arrives there, and the sensor's ``world-out`` link carries each
reading to ``ground``, which sends it down to its ``ground_base`` plus the
sensor's node id: ``127.0.0.27:5101``, the sensor being device 1 and
``ground`` device 0. ``ground`` binds ``127.0.0.28:5000``, where what the
ground sends up would arrive. Each reading is up to 16 bytes, its
``world-out-type`` says, so that what carries it down is sized for it.

The comments in its ``tcspecial`` section say which end of each link is which,
and they are worth reading before writing a configuration of your own.
Device commands are not used by a simple device such as this one: what it is
configured with is in the configuration file and is not changed while
tcspecial is running.

The simulator configuration has the sensor send one packet a second.
``make -C examples run-simple`` runs tcspecial on the example.

The thermostat example
----------------------
.. figure:: ../examples/thermostat/thermostat.svg
   :alt: The thermostat example: three temperature sensors of one place,
         converted to kelvin, voted on and sent to the ground, with a
         thermostat driving two heaters, each through a GPIO line whose
         switch reports what it was told to the ground. Two sensors are on
         an I2C bus and one on SPI, and each line is one of the kernel's
         dummy chip, which tcs-sim watches.
   :width: 100%

   ``examples/thermostat``: a trio of sensors, a vote, a thermostat, its two
   heaters, and the lines that say what the heaters are doing.

Its configuration, printed by tcs-cfge:
`thermostat.pdf <../examples/thermostat/thermostat.pdf>`__.

The worked example of computing aboard, and of surviving a part that fails.
Three temperature sensors -- ``temp_1``, ``temp_2`` and ``temp_3`` -- are read
together once a second as the group ``zone_temps``, which is what a
group is for: readings that will be compared are taken as close together as
the hardware allows.

The sensors are temperature sensors on the zone, as a vehicle would carry
them: ``temp_1`` and ``temp_2`` on an I\ :superscript:`2`\ C bus, of type
``i2c_tmass``, and ``temp_3`` a SPI peripheral, of type ``spi_tmass`` -- see
`Temperature Sensors on a Thermal Mass`_. They are in
``examples/thermostat-common/thermostat.ytcs``, which the example includes,
with the rest of the vehicle. The heaters' switches are GPIO lines 4 and 5 of
``/dev/gpiochip1``. On a desk every one of them is a simulated device, reached
over UDP at its ``sim_address``: the sensors at ``127.0.0.4:5201`` to
``5203``, where tcs-sim answers with the zone's temperature, and the switches
at ``5204`` and ``5205``, where tcs-sim takes what the vehicle drives them to
-- see `A GPIO Device`_. So the example needs no dummy device, no root and no
hardware. Flown, the buses and the chip are opened. The thermostat-yamcs
example has the same sensors and switches as this, at the same addresses, so
it and this are not run at once.

The three are sensors of *one place*, separated only because two parts cannot
occupy one point. ``temp_1`` and ``temp_2`` are TI TMP117s, and ``temp_3`` is a
different part on a different bus, a TI LM71, so that no one part number and
no one bus can take the whole trio out. Each part sends two signed bytes, big
endian, at 7.8125 thousandths of a degree a count: the TMP117's temperature
register, and the LM71's fourteen-bit reading in the top of its two bytes.
The heaters' lines are the enables of two TI TPS2553-1 power switches.

Each reading is converted to kelvin by its own ``to_kelvin`` node,
``to_k1``, ``to_k2`` or ``to_k3``, and each converted reading goes two ways:
to the ground through the gateway node -- at its ``ground_base``,
``127.0.0.3:5100``, plus each source's node id, so ``to_k1``, ``to_k2`` and
``to_k3``, ids 8 to 10, arrive on ports 5108 to 5110 -- and into
``consensus_temp`` as the input ``in0``, ``in1`` or ``in2``.

``consensus_temp`` is a ``vote``: one temperature out of the three by the
algorithm it names, ``median``, which takes the middle reading. A mean would be the wrong
arithmetic twice over -- it carries a bad reading into the answer in proportion
to how wrong it is, and waiting for all three turns one dead sensor into no
answer at all. The vote keeps the last reading from each input and produces a
value on every arrival once two of the three have reported, so a sensor that
stops reporting -- or never starts -- is outvoted by the two that are working.
A vote may also say how old a reading may be, ``age: "2 s"``: one older is
left out, and a vote left with fewer than two current readings produces
nothing and reports it on each arrival rather than acting on one sensor's
word. Fed 296.0, 296.1 and 270.0 -- two sensors warm and one stuck
cold -- it says 296 and the heaters stay off, where a mean would have said
287.4 and switched them on because one sensor had failed.

The voted temperature goes to the ground, on port 5100, and to ``thermostat``:
a thermostat holding the zone at its ``setpoint``, 293.15 K, with a
``half_band`` of 2.0, so the heaters switch two degrees either side of it and
the setpoint is in the middle of its own band. Its decision drives two
heaters, each switched by a GPIO line of its own,
``gpio-out-tmass1`` on line 4 and ``gpio-out-tmass2`` on line 5, which go on
and off together. Two of them, because one failing must not leave the zone
with no way to be warmed: either alone holds the band while the orbit is
warm, and both together hold it in the cold too. They are separate nodes so
that the ground can stop one and leave the other warming the zone.

The decision is not sent to the ground by the thermostat. Each heater's switch
is a ``gpio_inout``, which drives its line as a ``gpio_out`` does and reports:
every second -- ``state_interval: "1 s"`` -- it sends the last value it was
told, ``1`` or ``0``, to the ground, ``gpio-out-tmass1`` on port 5102 and
``gpio-out-tmass2`` on 5103. So the ground hears every second what each
heater was told, and a report lost on the way is made good by the next. What
it hears is what the switch was told and not what the heater did: a heater
that has failed takes what it is told and does nothing, and shows only in the
temperature. Disabled from the ground, like any node, a switch neither drives
nor reports.

The decision is asserted on every sample rather than only when it changes, so
the heaters are held at what the vehicle last decided and a decision that went
missing is corrected on the next sample.

No device here has a telemetry link of its own: the sensors' readings reach
the ground through their conversions, and the heaters' switches are drawn
into the gateway node. Tcs-sim counts each decision the vehicle drives the
switches to, and switches the heater each is joined to -- ``connects:
zone.heater_1`` -- by it.

The command binding on the gateway node says the ground may set the
thermostat's setpoint, and the running vehicle applies it: a ``SET_NODE``
naming that node and that attribute is taken on the node command link, the
value reaches the thermostat between stages of a pass, and the next pass
decides by it. The value goes as the setpoint's type, a kelvin -- the type of
what the thermostat reads -- and not as text: tcs-moc turns what is typed in
its panel into that, and refuses, without sending anything, text that is not
a temperature. The example's own XTCE, ``thermostat.xtce``, has the
command, ``set_thermostat_setpoint``, for a ground station that reads XTCE.
An attribute no binding mentions is refused, which is the point of writing
the bindings down, and the refusal says why: tcs-moc shows
the reason the vehicle sends -- ``no command binding says the ground may set
"thermostat.half-band": it is spelled half_band`` -- beside the status.

The simulator file beside it, ``thermostat-sim.yaml``, is a link to
``examples/thermostat-common/thermostat-sim.yaml``, which thermostat-yamcs,
the same vehicle with Yamcs as its ground station, links to too. Its world
holds the vehicle's physical model: a zone with two heaters of its own.
Each sensor reports the zone's temperature, from a place of its own on it, so
that what the three report is one temperature rather than three streams of
noise, which is what the model is for; tcs-sim switches each heater while the
vehicle has its switch on. So the loop closes through tcspecial: see
**The Simulator Configuration** below. Naming the ``thermostat`` node in the file's
``tcs-sim`` section closes it in tcs-sim alone instead, with no tcspecial
running.

The heaters are four watts each, and the zone's surroundings are 288.15 K,
just inside the plot's lower red, two half bands and a kelvin below the
setpoint; they swing half a kelvin either side over a ninety minute orbit
and wander a quarter of a kelvin. The zone starts at 292.15 K, a kelvin below
the setpoint and inside the band, every run alike. Either
heater alone settles the zone ten kelvin above its surroundings, above the
band, so one heater holds it and the thermostat cycles whichever are
working. So a heater disabled in tcs-sim's window -- an unpowered or failed
heater, see `Starting and stopping a device`_ -- shows in the temperature:
its switch goes on reporting what it is told, while the other heater, on
twice as long, holds the band; with both disabled, the zone falls
out of the band to its surroundings. ``make -C examples run-thermostat``
starts every device disabled, so press ``Enable`` on each, and ``Disable`` on a heater to take
it away. A run of the model with its sensors' errors, three orbits from each
of three seeds -- tcs-sim's tests
``the_thermostat_example_holds_the_zone_with_both_heaters`` and
``the_thermostat_example_holds_the_zone_with_a_heater_disabled`` -- has, with
both heaters, the zone never more than two half bands from the setpoint and
within one about three quarters of the time, the heaters on a quarter of the
time and switching together some seventy-five times an orbit; with one
disabled, the zone never more than two half bands from the setpoint, the
working heater on about half the time and the disabled one never heating;
and with neither, the zone falling from the band to its surroundings, as
cold as 287.1 K in the first orbit.

``make -C examples run-thermostat`` runs it, on a host with the kernel's
simulated chip.

The battery example
-------------------
.. figure:: ../examples/battery/battery.svg
   :alt: The battery example: a power monitor on an I2C bus and a shunt
         on a UDP socket, their readings made volts and amperes, the
         amperes counted into a state of charge by a program, and a
         thermostat shedding the science load when the charge runs low.
         Everything goes to the ground and to a log.
   :width: 100%

   ``examples/battery``: a power bus through an orbit, its charge counted
   aboard and its science load shed in eclipse.

Its configuration, printed by tcs-cfge:
`battery.pdf <../examples/battery/battery.pdf>`__.

A spacecraft's power system, and the example of a chip read register by
register, of a computation that is a program, and of physical with events in
it.

``monitor`` is a TI INA226 power monitor at ``0x40`` on an
I\ :superscript:`2`\ C bus, read as "Reading a chip register by register"
under An I\ :superscript:`2`\ C Device describes.
Each time it is opened its ``setup`` writes its configuration register, and
every ``polling_interval``, 500 ms, it is read for its bus voltage register: two
bytes, 1.25 millivolts a count, which ``bus_volts`` -- a ``to_value`` node in
volts -- makes the bus's voltage.
``shunt``, the shunt in the battery's lead, is the far end of a UDP socket
and sends the battery's current twice a second of its own accord, in
milliamperes, which ``battery_amps`` makes a value in amperes: more than
nought charging, less discharging.

Nothing aboard measures how full the battery is, so ``charge`` works it out:
a ``process`` node running ``examples/battery/charge.py``, which counts the
current coulomb by coulomb and answers the fraction of its capacity the
battery holds, as a ``ratio``. A program and not a built-in, because how a
battery's charge is estimated is a mission's business. A count drifts and
starts from a guess, so the program sets itself to full whenever the current
falls to nought, which on this bus happens only when the battery is full and
what would charge it is shunted.

``shedding`` is a thermostat on the charge, around 0.4 with a half band of
0.1: below three tenths it is asserted, and its decision, driven to
``science``, sheds the science instrument; above half it is unasserted and
the instrument comes back. The band is wide so that an eclipse sheds the load
once rather than at every reading near the edge. Every value and decision goes
to the ground, on ports 5100 to 5102 and 5106, and the ground may set the
setpoint through the command binding.

The physical model, in the world of ``battery-sim.yaml``, is the power system as
its parts: a ``sun``, a ``solar_array`` of seven amperes, two ``load``
components of two amperes each -- ``avionics``, never shed, and ``science`` -- a
``bus`` and a ``battery``, joined under ``connections``. The orbit is six
minutes, four tenths of it in shadow, and the battery a fifth of an ampere-hour,
so that a run on a desk sees a whole orbit in the time it takes to watch: the
battery charges at three amperes and fills, its current falling to nought; the
eclipse comes and it discharges at four; the charge falls below three tenths and
the science load is shed, halving the drain; and the sun returns, the battery
recovers, and the load comes back above half. Each change -- into shadow and
out, full, empty -- is an event of the model's, foreseen and met at its
moment: see **How the world moves** below.

``make -C examples run-battery`` runs it, once ``sudo
../tcs-helpers/bin/mk-kernel-dummies --on-this-host i2c`` has made the kernel's
``i2c-stub`` bus, whose chip at ``0x40`` tcs-sim keeps written as the INA226's
registers and points the monitor's path at; it makes sockets for the rest.
Loading the stub needs root, so this is the one example of the desk runs that
needs it, the price of flying a chip's registers as they are.

The orbit example
-----------------
.. figure:: ../examples/orbit/orbit.svg
   :alt: The orbit example: temperature sensors on a small spacecraft's
         inside and on its sunlit panel, and a monitor of its battery's
         voltage, each on a UDP socket, their readings made kelvin and
         volts, and a thermostat on the inside's temperature switching a
         heater. Everything goes to the ground.
   :width: 100%

   ``examples/orbit``: a small spacecraft through the Earth's shadow, its
   inside kept warm by a heater on its battery.

Its configuration, printed by tcs-cfge:
`orbit.pdf <../examples/orbit/orbit.pdf>`__.

**This example uses experimental and provisional parts of tcs-sim's
physical model, which may change or become unsupported.** "The vehicle in
its surroundings" in the tcs-sim design says what they are, and "Examples
that use provisional features" in ``examples/README.md`` which this example
uses. ``make -C examples run-orbit`` and ``tcsx orbit`` give tcs-moc
``--provisional-physical``, which it gives tcs-sim; tcspecial itself reads
no simulator file and runs the configuration as any other.

A 12U CubeSat in a 500 km orbit round the Earth, its solar cells on the face
turned to the Sun, the opposite face a radiator and the rest wrapped in
insulation. The orbit is a real one, 95 minutes, about 36 of them in the
Earth's shadow, and the run is in real time.

``inside_temp`` and ``panel_temp`` are temperature sensors on the
spacecraft's inside and on the panel its solar cells are on, each the far
end of a UDP socket, sending two bytes every second of their own accord in
the 7.8125 thousandths of a degree a TI TMP117 counts in, which ``inside``
and ``panel`` -- ``to_kelvin`` nodes -- make kelvin. ``monitor`` sends the
battery's voltage, two bytes of 1.25 millivolts a count, which ``bus_volts``
makes volts. ``heating`` is a thermostat on the inside's temperature, around
288.15 K -- 15 degrees Celsius -- with a half band of 1 K, and its decision,
driven to ``heater``, switches the heater. Every value and decision goes to
the ground, on ports 5100, 5103, 5104 and 5107, and the ground may set the
setpoint through the command binding, as in the thermostat example.

The physical model, in the world of ``orbit-sim.yaml``, is the spacecraft
in its surroundings: a ``sun`` at the Earth, its orbit worked out from its
altitude and its beta angle; a ``structure``, the box, whose panels and
inside are thermal masses lit by the sun as its attitude turns it and
radiating to space; and a battery of two cells with a solar array, two loads
and a 6 W heater, each heating the mass it is ``at``. The heater runs on the
battery's voltage, so in shadow, as the battery falls, it gives less; and the
inside sensor goes quiet below 6 V on the battery, or outside the TMP117's
rated range. Over an orbit, the panel falls by twenty kelvin or more in the
first ten minutes of shadow and warms past 300 K in the sun; the inside
follows more slowly, the heater holding it near the band through the shadow;
and the battery falls through the shadow and charges to 8.4 V in the sun.

The descent example
-------------------
.. figure:: ../examples/descent/descent.svg
   :alt: The descent example: a radar altimeter's altitude made metres and
         flown down by a guidance program, whose throttle drives the
         engine; a Doppler velocimeter made metres a second; and a touchdown
         switch. Everything goes to the ground and to a log.
   :width: 100%

   ``examples/descent``: a lander flown down from five hundred metres by a
   program, and a switch that says when it is down.

Its configuration, printed by tcs-cfge:
`descent.pdf <../examples/descent/descent.pdf>`__.

A lander's terminal descent over the Moon, and the example of a computation
that drives a device with a value, and of a device that speaks the moment
something happens.

``radar``, a radar altimeter at the far end of a UDP socket, sends the
altitude ten times a second, in centimetres, which ``altitude`` -- a
``to_value`` node in metres -- makes a value. ``guidance`` is a ``process``
node running ``examples/descent/guidance.py``, which works out the rate of
descent from the altitudes by an alpha-beta filter, flies a rate in proportion
to the altitude -- six hundredths of it a second, between twenty and one --
and answers the throttle that holds the lander's weight and closes the gap
between the rate it has and the rate it wants, as a ``ratio``. Its answers go
by its ``moc-out`` link to ``engine``, the engine's throttle, which is
driven with a value: four bytes of millionths, read by tcs-sim as the
ratio guidance answered. Half a metre up guidance cuts the engine for good,
and the lander drops the rest.

``doppler``, a Doppler velocimeter, sends the velocity five times a second,
which ``descent_rate`` makes metres a second, for the ground.
Guidance does not take it: a process takes the one type its ``type-in``
states, and guidance's is ``metre``. ``touchdown`` is a switch on a landing leg, sending ``1`` on
the ground and ``0`` off it, straight to the ground.

The physical model, in the world of ``descent-sim.yaml``, is an ``engine`` of
four and a half kilonewtons with a hundred kilograms of fuel, and a ``body`` of
a tonne and a half, five hundred metres up and falling at twenty metres a second
in the Moon's gravity, the engine's force and the fuel it burns joined to it.
The body falls by the rocket equation in closed form, and the moment it reaches
the ground -- which no closed form gives -- is found ahead of time and met
exactly. tcs-sim's touchdown switch waits on the model for that moment
rather than for its next turn to send, so the vehicle hears of the landing
when it happens. A run lands in about seventy-five seconds, at a metre and a
half a second, with a third of the fuel left.

``make -C examples run-descent`` runs it, on any desk. The lander does not
start falling until a simulated device is started -- the run begins when
one first
asks the model anything -- so enable ``engine`` and ``radar`` in tcs-sim first,
and the rest after.

The lander example
------------------

Its two configurations, printed by tcs-cfge:
`lander-a.pdf <../examples/lander-a/lander-a.pdf>`__ and
`lander-b.pdf <../examples/lander-b/lander-b.pdf>`__.

A lunar landing in two dimensions, flown by hand: two tcspecials, one for
each axis, read a joystick in tcs-sim's window and drive the
lander's thrust with it, and send its position, velocity and acceleration
down through Yamcs. ``lander-a`` flies the X axis and ``lander-b`` the Y
axis; one tcs-sim simulates the devices of both, in one world, from the
simulator file they share, ``examples/lander-common/lander-sim.yaml``, each
device there saying whose it is. The design is in `The lander example
design <lander-design.html>`__.

Its ground station, ``examples/lander/lander_yamcs.py``, makes a landscape
at random from a seed -- ``--seed N``, or one it chooses and says -- and
starts Yamcs, with a relay between Yamcs and each vehicle that holds
everything 1.3 s each way, the time light takes from the Moon; tcs-sim
with both configurations; and both tcspecials. The lander is flown from
tcs-sim's window, and the MOC's window shows what arrives through
Yamcs, 1.3 s later.

The MOC's window also commands the lander. Its Restart button sends a
command up through ``lander-b``'s gateway to the device ``restart``,
which starts the lander again. A landed lander stands on the pad until
thrust greater than its weight lifts it off again. The lander starts
again by itself, with a full tank, after a pause following a crash, or
after 10 s on the pad following a landing, and tcs-sim's Autoland flies
it, unless a hand flew any of the flight before.
Each command reaches the lander 1.3 s after it is sent, and is seen 1.3 s
after that.

The MOC's sky is tcs-sim's, sent down: ``lander-a``'s device ``sky``
sends the stars a few to a packet, round and round, and the sky fills in
as they arrive, a packet lost leaving it thinner until a later pass. Once
the ground has every star it sends a quench up through ``lander-a``'s
second gateway, ``gateway_sky``, to the device ``sky_quench``, and the
stars stop. The quench has a gateway of its own because a gateway passes
what the ground sends to every device it feeds, and ``autorestart``,
which ``lander-a``'s first gateway once fed, would have taken a quench
for an order. The design gives the stars' records in
"The sky, sent down".

Closing either window stops everything:

.. code-block:: console

   $ make -C examples run-lander

or, installed, ``tcsx lander``.

.. figure:: ../examples/lander-a/lander-a.svg
   :alt: lander-a, the X axis: devices reading the lander's X position,
         velocity and acceleration, its fuel and the joystick's X, each
         made a value and sent to the Yamcs gateway, with the stars of the
         sky; the joystick's X also drives the X thruster. strobes, a
         rectangular wave, drives the lights device. A second gateway,
         gateway_sky, passes the quench to sky_quench.
   :width: 100%

   ``lander-a``, the X axis.

.. figure:: ../examples/lander-b/lander-b.svg
   :alt: lander-b, the Y axis: devices reading the lander's Y position,
         velocity and acceleration and the joystick's Y, each made a value
         and sent to the Yamcs gateway, with whether it has landed or
         crashed; the joystick's Y also drives the Y thruster. The gateway
         passes what the ground sends to the restart device.
   :width: 100%

   ``lander-b``, the Y axis.

The simple-app example
----------------------
.. figure:: ../examples/simple-app/simple-app.svg
   :alt: The simple-app example: a device that is a program, lorem, sending
         a line of text one word per packet through the gateway node gateway-1
         to the ground station program lorem_gateway.
   :width: 100%

   ``examples/simple-app``: a device that is a program, and a ground station
   that prints what it sends.

Its configuration, printed by tcs-cfge:
`simple-app.pdf <../examples/simple-app/simple-app.pdf>`__.

A device need not be hardware. ``lorem`` is an ``app_dev`` node: a program,
``lorem_dev.py``, written in Python 3, that tcspecial starts from the
configuration with the argument
``1`` and talks to over the file interfaces an app node is run with. It sends
the first line of the lorem ipsum text one word per packet, then a packet
holding the line terminator.

tcspecial sends the words to the gateway node on the ground, ``gateway-1``, at
its ``ground_base``, ``127.0.0.31:5100``, plus ``lorem``'s node id, 1: port
5101. The ground is ``lorem_gateway``, the example's second program. It gets
the words from ``gateway-1`` with
``tcsmoc::gateway::GatewayReceiver::receive_into``, into a buffer it made
before it started listening, prints each with one space
between them, and stops at the end of the line. ``gateway-1`` states no
``address``, because nothing goes back up to the vehicle.

Before its first word, ``lorem_gateway`` sends a ``CONNECT`` of its own,
carrying the configuration's checksum, and sends it again each second until
the vehicle answers with that checksum: a vehicle sends nothing down until it
has taken one, and a station that only listens cannot count on another
station's having sent it. It sends from the configuration's ``tcs_cmd.send``,
so tcs-moc cannot be run on the same configuration beside it. ``-v`` says when
it is matched; a vehicle answering with another configuration's checksum is
said whatever the flag. ``ping_gateway.py`` does the same as soon as it has
started the vehicle, and ``--pings`` waits for the match before its first
ping. Through ``tcsmoc::listening`` in Rust and ``tcsmoc.listening`` in
Python, either of which a station of your own that only listens can use.

Both programs are beside the configuration: the device is a Python 3 script
that uses only the standard library, and the ground station is a Rust crate.
``make -C examples run-simple-app`` checks that ``python3`` is installed -- 3.6
or later -- builds the vehicle and the ground station, runs them together,
prints the line, and stops. ``make -C examples check-python3`` makes the check
on its own.

The beacon example
------------------
.. figure:: ../examples/beacon/beacon.svg
   :alt: The beacon example: tcspecial sending a beacon every five seconds to
         the ground station beacon, which shows it on the beacon panel
         -- an indicator, the time the last one arrived, and what it said.
   :width: 100%

   ``examples/beacon``: a beacon, and a window watching it.

Its configuration, printed by tcs-cfge:
`beacon.pdf <../examples/beacon/beacon.pdf>`__.

What a ground station knows about a spacecraft without asking it anything.
tcspecial sends a beacon from ``beacon.send`` to ``beacon.recv`` for as long
as it runs, over a socket of its own and whether or not anything has connected
to it -- every ``beacon.reset_interval`` until a MOC connects, and every
``beacon.default_interval`` after -- so this example commands nothing, and
still says whether the vehicle is alive, which build it is, and whether the
configuration it is serving is the one the ground read. Since nothing here
connects, its beacons go every ``beacon.reset_interval`` throughout.

The ports are the example's own, a hundred above the other examples', so the
watcher can be left running while another example is looked at. Its one
device, ``sensor``, is there because a configuration describes a vehicle and
a vehicle with nothing aboard is not one; its readings reach the ground over
``device_telemetry`` and have nothing to do with the beacon.

It is also the example of how a ground program is put together, because almost
none of it is the program's own:

* ``tcsmoc::beacon`` binds the socket, reads each datagram, counts the
  beacons that did not arrive, compares the digest each one carries with the
  ground's own, and says how stale the last one is as a stage: Unheard, Heard,
  Aging or Waiting. There is no toolkit in it, so a ground station with no
  screen -- a logger, a test -- uses exactly this.
* ``tcs-ui`` holds the panel, as markup other windows import, and works out
  what to show on it: which colour the indicator is, and the two lines beside
  it.
* ``beacon``, the program in the example, reads the configuration to
  find where the beacons are, starts the loop on a thread of its own, and puts
  each pass in the window.

A beacon is a line of text, at most 230 bytes and with no newline at the
end: ten fields with a colon between each -- the name ``tcspecial``, the
version as ``major.minor.patch``, the configuration's SHA-256 digest as 64
lower-case hex digits, the beacon's number in decimal, the restart flag,
written ``restart`` from every start of tcspecial -- the first included --
and from its taking a restart, until it takes a ``CONNECT`` carrying its
configuration's checksum, and ``normal`` otherwise, the flight check --
``flight`` where the run has no test code in it and the build none that could
be, ``test`` otherwise, see `Test code and the flight check`_ -- the
memory flag -- ``locked`` where tcspecial's memory is locked into RAM,
``unlocked`` where it runs without the lock, see `Locking memory`_ -- the
status flag -- ``ask-status`` where something QUERY_STATUS answers for is
wrong, ``status-ok`` otherwise, see `The vehicle's status: QUERY_STATUS`_ --
the link digest -- the
SHA-256 of what tcspecial worked out of its configuration, its ports, APIDs and
consolidations, as ``tcs-verify --links`` prints them, as 64 hex digits --
and the interface's digest, as 32 hex digits:

.. code-block:: text

   tcspecial:0.1.0:00f794c5cc1d619f9ff082ae70f5ffdd2b8e83b73d4ac6743a4b278c028a28ed:42:normal:flight:locked:status-ok:89ab...4567:0123...cdef

It is text so that it can be read as it is, in a packet capture, a log or with
any UDP listener, with nothing to decode it. Its layout is stated in XTCE, in
``tcsprotocol/xtce/beacon.xtce``, as ten text fields -- each but the last
ended by its colon -- and nothing else, so a ground system that reads XTCE can
read it too. That is what goes on the wire; what the window shows on its ``Last
msg:`` line is written for the window, as ``tcspecial v0.1.0 sha256``, the
digest, ``FLIGHT`` or ``TEST``, and ``MEMORY NOT LOCKED`` and ``ASK
STATUS`` where the flags say so. tcspecial writes each beacon, and
``tcsmoc::beacon`` reads it, with
``tcsprotocol::Beacon``, which the Python in
``python/tcsprotocol/beacon.py`` calls through tcsmoc-python, so the two read
a beacon by the same code. The example's test writes the beacon it sends the
same way. A beacon is read strictly: anything with a field out of its form, an
eleventh field, a trailing colon or newline, or more than 166 bytes, is not a
beacon.
A beacon whose configuration digest, link digest or interface digest is not
the station's says so first on that line -- ``CONFIGURATION DIFFERS``,
``LINKS DIFFER`` or ``INTERFACE DIFFERS``, naming both -- and the station is
not matched while it does.

tcs-moc shows that same panel from that same library, in a row beside its
command link. That is the point of their being apart: what a beacon means is
one thing wherever it is shown, and an operator who has read one window has
read the other.

After the indicator, on the panel's ``Status:`` row, is the stage the indicator
is at, in a word -- Unheard, Heard, Aging or Waiting, as the table under
`Beaconing <tcs-moc.html#beaconing>`__ gives them -- which changes as the stage
does.

Under the panel is a button that starts and stops tcspecial, so that the
indicator can be watched coming on with the first beacon and going out after
the last. The window opens with it saying **Start tcspecial**, because
tcspecial is not running. Pressed, it starts tcspecial on the same
configuration and says **Stop tcspecial**; pressed again, it stops tcspecial
with ``kill()`` and says **Start tcspecial**, which is where it began. Closing
the window stops tcspecial too, and a tcspecial that stops by itself puts the
button back to **Start tcspecial**.

``make -C examples run-beacon`` builds both programs and opens the window. The
watcher opens a window, so it wants a display.

The ping example
----------------
.. figure:: ../examples/ping/ping.svg
   :alt: The ping example: the ground station ping_gateway.py sends a ping up to
         the gateway node, which hands it to the ping node by its moc-out
         link; the ping node answers with the vehicle's time on the end, and the
         answer comes back down through the gateway node to the ground, beside
         the beacon panel.
   :width: 100%

   ``examples/ping``: a ping, answered by the vehicle and timed by the ground.

Its configuration, printed by tcs-cfge:
`ping.pdf <../examples/ping/ping.pdf>`__.

The one exchange that shows how long the link takes each way, and how far the
two ends' clocks are apart. The ground station sends ``ping #<count> <time>``
up to the gateway node, which binds ``address:port`` aboard and hands it by its
``moc-out`` link to the ``ping`` node. The ``ping`` node answers with the
ping, a space, and the vehicle's time, and sends that by its ``world-out``
link back to the gateway node and so down to the ground, at ``ground_base`` plus
its node id. Each time is seconds since the UNIX epoch to the nanosecond:
``1760900000.000000001``. What a ping and its answer say is
``tcsprotocol::node::vehicle::ping``.

The ground station is a Python 3 program, ``ping_gateway.py``, that reads its
configuration through libtcsmoc-c's reader -- its window is tkinter -- and
asks libtcsmoc-c where each link arrives and what the configuration's digest
is. A beacon is text and
needs nothing to read; the interface digest it is compared with is worked
out with tcsxtce, tcs-xtce's runtime, which is taken from the tcs-xtce
checkout beside this tree, ``../tcs-xtce``. It shows the beacon
panel, the last ping sent and when, the last answer received and when, and
three times:

* **Round trip**: the ground sending the ping to the ground receiving the
  answer, on the ground's clock at both ends.
* **MOC to tcspecial**: the ground sending it to the vehicle having it.
* **tcspecial to MOC**: the vehicle having it to the ground receiving the
  answer.

The last two are each read across two clocks, so each includes how far apart
those clocks are, and either may come out negative; their sum is the round
trip whatever the offset, which is how to tell a clock that is out from a link
that is slow.

The window is in two boxes on white, ``Beacon`` and one titled with the node
being pinged, each with a flat border. Both are laid out alike: a label on the
left of each row and every value starting at one place after the labels. In
the second, ``Sent:`` and ``Received:`` each show a message and its time on one
row, and ``Round trip:``, ``MOC to tcspecial:`` and ``tcspecial to MOC:`` the
three times, with a line about the times under them and the ``Send ping``
button centred at the bottom. Every field and button is in 12-point plain
type. Before there is anything to show, each field shows the shape of what
will be there -- ``<none>``, ``--:--:--.---------``, ``--.------ ms`` -- as the
beacon box does. tcs-moc's ping window shows the same rows, laid out as its
own. ``Send ping`` is the default button: Enter or Space presses it.

Pressing ``Send ping`` clears the time received and the three
times until that ping's own answer arrives -- an answer is matched to its ping
by the count. An answer to an earlier ping is still shown as the last thing
received, and changes none of the times.

The ground station is built the way the ``beacon`` program is, from two halves
and a little of its own, and the halves are the same ones in Python:
``python/tcsmoc/beacon.py`` is ``tcsmoc::beacon``,
``tcs-ui/python/tcs_ui/beacon_panel.py`` is ``tcs-ui``'s panel, and
``python/tcsprotocol`` holds the ping format and what a ground station reads
out of a configuration. It reads either spelling through libtcsmoc-c's
reader, the one every program reads a configuration with, and asks
libtcsmoc-c for the digest it compares each beacon's with rather than working
it out a second time. What little it works out for itself is written in
Python as well as Rust, and the example's tests hold the two to one
another: the Python's own tests use the Rust tests' examples, one test checks
that the Python reads the same ports from ``ping.xtcs`` as the Rust does from
``ping.ytcs``, and one plays the vehicle with the Rust -- the ping answered by
the function the ``ping`` node answers with, the beacon packed as tcspecial
packs it -- against the ground station. ``cargo test`` runs them all.

The ground station starts the vehicle itself -- tcspecial from the build, on
the same configuration -- and kills it when it exits, however it exits: if the
ground station is killed or crashes, the kernel kills tcspecial. So a vehicle
is running exactly while its ground station is. ``--no-vehicle`` starts none,
for a tcspecial run in another terminal.

Every example program -- ``beacon``, ``ping_gateway.py`` and ``lorem_gateway``
-- takes ``--yaml`` or ``--xml``, but not both, saying which of its example's
two configuration files to read: they say the same thing. With neither,
``beacon`` and ``lorem_gateway`` read the YAML and ``ping_gateway.py`` the XML.
A file named on the command line beside one of the two has to be the spelling it
asks for, and the vehicle the program starts reads the same file.

``make -C examples run-ping`` checks for Python 3 and tkinter, builds the
vehicle and tcs-verify, and runs the ground station, which starts the vehicle
and stops it when the window is closed. With no display, ``python3
examples/ping/ping_gateway.py --pings 3`` starts the vehicle, sends three pings,
prints each answer and its times, and stops both. Every port the example uses is in
the seven thousands, which no other example uses.

tcs-moc pings it too. ``make runmocy TCSPECIAL_CONFIG_FILE=examples/ping/ping``
runs the MOC on the example, and a configuration with a ``ping`` node the
ground can reach both ways -- a gateway node binding an address with a link to
it, and its link back down -- gives the MOC a ``Ping node`` button
beside ``Command``. It opens the same panel, in a window of its own: the
button, the ping sent and the answer, and the three times. Both ground stations
keep them by the same rules, ``tcsmoc::ping`` in Rust and
``examples/ping-common/ping_ground.py`` in Python. ``examples/ping-common``
holds what the ping example shares with ping-yamcs, the ping link, the
window and the ``ping`` node, in ``ping-common/ping.ytcs`` and its XML,
which both configurations include, and is not an example itself.

The ping-yamcs example
----------------------
.. figure:: ../examples/ping-yamcs/ping-yamcs.svg
   :alt: The ping-yamcs example: ping_yamcs.py, through Yamcs, sends a ping
         as a CCSDS telecommand up to the gateway_yamcs node, which takes the
         header off and hands it to the ping node; the answer goes back down
         through the gateway node, which puts a header on it, to Yamcs, beside
         the beacon, also with a header, and ping_yamcs.py's window shows
         both.
   :width: 100%

   ``examples/ping-yamcs``: the ping example with Yamcs between the ground
   station and the vehicle, over CCSDS packets.

Its configuration, printed by tcs-cfge:
`ping-yamcs.pdf <../examples/ping-yamcs/ping-yamcs.pdf>`__.

The ping example with Yamcs (https://yamcs.org) at the ground end. The
vehicle is the same -- a ``ping`` node that answers each ping with its time
on the end -- and so are the three times. What differs is the configuration's
gateway, ``yamcs``, which puts a CCSDS primary header on every packet to and
from the ground: see `What the vehicle answers to`_. The beacon is
telemetry of APID ``0x100``; CONNECT and its answer are on ``tcs_cmd.apid``,
``0x101``; a ping goes up as a telecommand of the gateway node's
``apid_base``, ``0x200``, and its answer comes down as telemetry of
``apid_base`` plus the ping node's node id, ``0x201``.

``examples/ping-yamcs/ping_yamcs.py`` runs it, with the Yamcs release
``YAMCS_HOME`` names, or, where it names none, Yamcs 5.14.0, fetched the first
time, checked and kept in ``~/.cache/tcspecial``; Yamcs needs Java:

.. code-block:: sh

   make -C examples run-ping-yamcs
   python3 examples/ping-yamcs/ping_yamcs.py --pings 3

It writes a Yamcs configuration from the tcspecial one into a run directory,
``/tmp/ping-yamcs`` unless ``--run-dir`` says, so that the ports and APIDs are
stated once. The mission database is tcspecial's own XTCE,
``tcsprotocol/xtce``, as it is, and ``tcs-ccsds.xtce``, generated from the
configuration by ``python/tcsprotocol/yamcs.py`` with a container or a
command for every APID it counts: the CCSDS header, what follows it on each
APID, and CONNECT and the ping, behind a header. Yamcs's links, one on each
port, are generated alongside: see `What the vehicle answers to`_. Nothing in it
is written by hand per APID, so a node added to the configuration -- a device
nothing touches, or another source drawn into the gateway node -- has its
container in Yamcs the next time the example runs. The ping and its answer are
laid out by the ping node's interface document,
``tcsprotocol/xtce/ping.xtce``: a ping goes up as the document's command,
``/TcsYamcs/Ping``, its text split into the arguments ``Count``, ``SentSeconds``
and ``SentNanoseconds`` by the code tcs-xtce generates from the document,
which ``python/tcsprotocol/ping.py`` calls, and its answer comes down as the
document's parameters, ``/TcsYamcs/ReplyCount``, ``/TcsYamcs/ReplySentSeconds``
and the rest, which are put together again into the answer's text. Yamcs shows
both, in its command history and its parameters, as the text they are. It starts
Yamcs on that, and tcspecial on the configuration, each stopped when it
exits, however it exits -- the kernel is told to kill both if it is killed;
has Yamcs send CONNECT until the vehicle answers with the configuration's
checksum; and then sends pings through Yamcs and reads the answers back,
over Yamcs's REST API.

Its window is the ping example's, the beacon panel and the ping panel, with
``Send ping`` sending each ping through Yamcs. The beacon panel is given the
beacon's own bytes, which ``tcs-ccsds.xtce`` keeps whole as the
``BeaconBody`` parameter, so that it checks the configuration's checksum and
the beacon's number, and ages the indicator, as the ping example's does from
its socket. With ``--pings`` there is no window, and it prints the first
beacon and each exchange:

.. code-block:: text

   connected: the vehicle is running this configuration
   beacon: tcspecial v0.1.0 sha256 3b009aad8da5e8b95e5532729baefbcdd32ff19bfa3aa7155ce42680db179501
   sent: ping #1 1793562467.079578927
   received: ping #1 1793562467.079578927 1793562467.091478556
   times: round trip 11.421073 ms, up 11.899629 ms, down -0.478556 ms

Yamcs's web interface, at ``http://localhost:16090``, shows every packet and
parameter meanwhile. An answer's arrival time is when Yamcs acquired it,
which Yamcs gives to the millisecond, so the two halves of a short round trip
can come out a fraction of a millisecond either side of nought.

Yamcs sends its commands from a port the system chooses and takes the
answers on the same socket, so the configuration's ``tcs_cmd.send`` is
``127.0.0.1:0``: commands from any port of this host, each answer going back
to the port its command came from. ``device_command.source_base`` is too,
for QUERY_THREADS, which Yamcs sends on the node command link: see `The
memusage example`_.

Starting Yamcs, its REST API, CONNECT and the beacon through Yamcs are
``python/tcsmoc/yamcs_ground.py``'s, which `The thermostat-yamcs example`_
shares, as it shares the Yamcs templates beside it.

The memusage example
--------------------
.. figure:: ../examples/memusage/memusage.svg
   :alt: The memusage example: memusage.py has Yamcs send QUERY_THREADS to
         tcspecial's node command link, which answers on the same link with
         the memory the whole process has and every thread's stack: the
         gateway node's, the three ping nodes', and tcspecial's own. Yamcs
         runs an instance for each tcspecial it is given.
   :width: 100%

   ``examples/memusage``: how much memory tcspecial has, and how deep each
   of its threads has been into its stack, watched through Yamcs.

Its configuration, printed by tcs-cfge:
`memusage.pdf <../examples/memusage/memusage.pdf>`__.

A vehicle to watch the memory of: a ``gateway_yamcs`` node and three ping
nodes, ``ping1``, ``ping2`` and ``ping3``, each a thread of its own, answering
to Yamcs. Nothing is pinged. ``examples/memusage/memusage.py`` has Yamcs send
QUERY_THREADS every five seconds and prints what comes back: what the whole
process has mapped, has resident and has locked, the limit on what it may
lock; where what it maps is, part by part; and a line for each thread --
what it is for, the node it belongs to, the most of its stack it has used,
of the stack it was given, and, for a node's thread, what of the heap the
node built as it started:

.. code-block:: text

   memusage: 16.2 MiB mapped, 12.8 MiB resident, 0 KiB locked, limit 8192 KiB; 11 threads
     code                       11.0 MiB
     libraries                  3736 KiB
     main-stack                  272 KiB
     thread-stacks               800 KiB
     heap-in-use                 232 KiB
     heap-free                    32 KiB
     large-blocks                  0 KiB
     other                       284 KiB
     main                        100 KiB of   8184 KiB    1%
     signals                       7 KiB of     32 KiB   21%
     node gateway                 12 KiB of     64 KiB   18%  built 3 KiB
     node ping1                    7 KiB of     64 KiB   11%  built 2 KiB
     ...
     commands                     40 KiB of    256 KiB   16%

That is a debug build run with ``--no-memlock`` on a desk whose limit is 8
MiB: locked, it would need a limit of more than the 16.2 MiB it maps. The
parts add up to what is mapped: ``code`` is tcspecial's own file,
``libraries`` every other file, ``thread-stacks`` every stack but the first
thread's, the three ``heap`` parts the allocator's, and ``other`` the rest
-- guard pages, what each thread keeps of its own. See `Where the memory
is`_, `How deep each thread has been`_ and `Locking memory`_.

It runs with Yamcs found or fetched as ping-yamcs's is:

.. code-block:: sh

   make -C examples run-memusage
   python3 examples/memusage/memusage.py --polls 1

Given more than one configuration, it watches a tcspecial on each in the one
Yamcs, an instance for each, as `More than one tcspecial on a vehicle`_
says: ping-yamcs uses other ports and keeps another state file, which
tcs-conflict says can run beside it:

.. code-block:: sh

   make -C examples run-memusage \
       MEMUSAGE="examples/memusage/memusage.xtcs examples/ping-yamcs/ping-yamcs.xtcs"

Each instance is named after its configuration's file, ``memusage`` and
``ping_yamcs`` here, and has a parameter list, ``memusage``, of the answer's
parameters, which Yamcs's web interface, at ``http://localhost:18090``,
shows: ``/TcsLink/MappedBytes`` and the rest, and ``/TcsLink/Threads``, an
array of each thread's role, node, stack and deepest. A configuration it is
given must answer to Yamcs, and take node commands from any port --
``device_command.source_base`` with port 0 -- since Yamcs sends
QUERY_THREADS from a port the system chooses; memusage.py refuses one that
does not, saying what to change. ``--no-memlock`` runs each tcspecial without
the lock, ``--interval`` sets how often it asks, and ``--polls`` how many
times before it stops.

The thermostat-yamcs example
----------------------------
.. figure:: ../examples/thermostat-yamcs/thermostat-yamcs.svg
   :alt: The thermostat-yamcs example: the thermostat example's sensors,
         conversions, vote, thermostat and heaters, with a gateway_yamcs
         node that sends each conversion's, the vote's and each heater
         switch's data down to Yamcs as CCSDS telemetry, one APID each,
         where each is a temperature in kelvin or a switch on or off.
   :width: 100%

   ``examples/thermostat-yamcs``: the thermostat example with Yamcs
   between the ground station and the vehicle, over CCSDS packets.

Its configuration, printed by tcs-cfge:
`thermostat-yamcs.pdf <../examples/thermostat-yamcs/thermostat-yamcs.pdf>`__.

The thermostat example with Yamcs at the ground end, as ping-yamcs is the
ping example with it. The vehicle is the thermostat's, and so is the
simulator file, with the physical model tcs-sim joins its simulated devices
to: each
example's is a link to ``examples/thermostat-common/thermostat-sim.yaml``,
so that each is found beside its configuration by name. The vehicle is
written once, in ``examples/thermostat-common/thermostat.ytcs`` and its
XML, which both configurations include: the three sensors, the
conversions, the vote, the thermostat and its log, the heaters' switches,
the ``zone_temps`` group and the setpoint's binding. Each example's own file
has its ``tcspecial`` section and its gateway node, called ``gateway`` in
both. The two cannot run at once, their sensors and their heaters being
the same, so they answer whether tcs-sim is ready at one address. What differs is the
gateway, ``yamcs``: the beacon is telemetry of APID ``0x110``, CONNECT and
its answer are on ``0x111``, and each source drawn into the gateway node
comes down as telemetry of its ``apid_base``, ``0x400``, plus the source's
node id -- ``consensus_temp`` on ``0x400``, ``gpio-out-tmass1`` and
``gpio-out-tmass2`` on ``0x402`` and ``0x403``, and ``to_k1`` to ``to_k3`` on
``0x408`` to ``0x40a``.

The mission database gives each of them a parameter of the type the
configuration says its data are (see `What the vehicle answers to`_): the
conversions and the vote are temperatures in kelvin, and each heater's
switch, which reports what it was told, is a decision, on or off. Nothing is
added to the configuration for it: the type is what tcs-moc's plot window and
the F´ bridge already read there.
Yamcs's web interface, at ``http://localhost:17090``, shows them so.

Beside them is one parameter the vehicle does not send:
``world_ambient_temp``, the simulated world's ambient temperature, the
``ambient_temp`` under ``world:`` in the simulator file. It is a local
parameter, in kelvin, with no packet to read it from; ``thermostat_yamcs.py``
reads the figure with ``tcs-verify --ambient``, which finds the simulator file
beside the configuration as tcs-sim does, and sets it in Yamcs once the vehicle
has answered CONNECT. So Yamcs has the zone's surroundings beside the zone,
and the configuration's diagram has nothing called ambient. A simulator file
whose world states no ambient temperature gives the run none, and the
program says so.

``examples/thermostat-yamcs/thermostat_yamcs.py`` runs it, with Yamcs found
or fetched as ping-yamcs's is:

.. code-block:: sh

   make -C examples run-thermostat-yamcs
   python3 examples/thermostat-yamcs/thermostat_yamcs.py --seconds 120

It starts Yamcs, tcs-sim, with every device sending from the start, and
tcspecial once tcs-sim is ready, each killed with it; has Yamcs send CONNECT
until the vehicle answers with the configuration's checksum; and reads the
parameters back over Yamcs's REST API. Its window shows the beacon above
the zone's temperature, each reading, and each heater's switch, on or off.
With ``--seconds`` there is no window, and it prints what arrives, and a line
each time a heater's switch changes, of these forms:

.. code-block:: text

   connected: the vehicle is running this configuration
   read: consensus_temp <T> K, to_k1 <T> K, to_k2 <T> K, to_k3 <T> K,
   world ambient 288.150 K, gpio-out-tmass1 off, gpio-out-tmass2 off
   switched: gpio-out-tmass1 off -> on; consensus_temp <T> K, ...

tcs-sim draws a window of its own, so it wants a display. Its own ports are
in the seventeen thousands, apart from the thermostat example's, but its
sensors and its heaters' switches are thermostat-common's, simulated at the
thermostat example's ports -- 5201 to 5203 for the sensors, 5204 and 5205
for the switches -- so the two are not run at once.
Because tcs-sim is given ``--sending``, both heaters start enabled; press
``Disable`` on a heater's switch in tcs-sim's window to take it away, and its
line goes low and stays low, which Yamcs shows, while the zone falls behind
in the cold part of the orbit.

The tees example
----------------
.. figure:: ../examples/tees/tees.svg
   :alt: The tees example: a command from the ground goes up to the gateway node
         ground and on to echo, a tee-gateway, which sends it to the heater and
         back down to the ground; the sensor's readings go to readings, a
         tee-device, which sends them down to the ground and on to dropped,
         a null-gateway; the spare device's data goes to unheard, a
         null-device.
   :width: 100%

   ``examples/tees``: a command copied back to the ground, a reading copied
   aboard, and data dropped.

Its configuration, printed by tcs-cfge:
`tees.pdf <../examples/tees/tees.pdf>`__.

The four nodes that do nothing to what passes, each taking one stream. What
the ground sends goes up to the gateway node ``gateway``, which binds
``127.0.0.34:8600`` aboard, and leaves it for ``echo``, a ``tee-gateway``. The
tee sends each command on by its ``moc-out`` to the ``heater``, as it was
going, and again by its ``world-out`` back to ``gateway`` -- so the ground sees
what the vehicle was told, arriving at ``ground_base`` plus ``echo``'s node
id, ``127.0.0.33:8701``. The ``sensor``'s readings go to ``readings``, a
``tee-device``, which sends each down to the ground at ``127.0.0.33:8704`` and
again by its ``moc-out`` to ``dropped``, a ``null-gateway``, standing where
something aboard that took readings as commands would be. The ``spare``
device's data goes to ``unheard``, a ``null-device``: nobody wants it yet.

A link cannot carry one stream into the other, so the tees are what the
copies cross by. Each tee has two data sources, so each link out of one is
written under the source it leaves by.

``make -C examples run-tees`` runs tcs-moc on the example, which starts
tcspecial and tcs-sim. ``tcspecial/tests/tees.rs`` flies it, with its sockets
moved to ports nothing holds: a command sent up reaches the heater and comes
back down, and a reading reaches the ground. Every port the example uses is in
the eight thousands, which no other example uses.

The consolidator example
------------------------
.. figure:: ../examples/consolidator/consolidator.svg
   :alt: The consolidator example: sun, a u16 every second, wheel, an i32
         four times a second, and battery, a u8 every five seconds, each send
         to housekeeping, a consolidator; battery sends to battery_age too, a
         program aboard, which sends housekeeping how many seconds since the
         battery last reported. housekeeping sends one datum when all four
         are new or every two seconds, nine bytes: the four, or their
         defaults until they have reported, down through gateway to
         127.0.0.13:5102, where the ground decodes it as a structure.
   :width: 100%

   ``examples/consolidator``: three sensors' readings and the battery's
   age sent down as one datum, a structure of them.

Its configuration, printed by tcs-cfge:
`consolidator.pdf <../examples/consolidator/consolidator.pdf>`__.

Three sensors, each reporting at its own pace and in its own type: ``sun``, a
``u16``, every second; ``wheel``, an ``i32``, four times a second; and
``battery``, a ``u8``, every five seconds. ``housekeeping``, a
``consolidator`` computation, takes all three at its inputs, named in its
``world-in``, and sends one datum -- a *consolidation* -- when every input
has something new (``all_new``) or every two seconds whatever has arrived
(``interval``).

A held reading looks, in the datum, like a new one, so a battery quiet for
an hour would go down as though it had just reported. The example says how
old the battery's reading is with a member of its own, as `What defaults
mean`_ suggests: ``battery_age``, an ``app_all_veh`` node whose program,
``examples/consolidator/battery_age.py``, is sent the battery's readings
too and sends ``housekeeping``, every second, a ``u16`` of the seconds
since the last one -- 65535 before the first. It is ``housekeeping``'s
fourth input, and goes down beside the charge it is about.

The datum is a structure of the four, in the order ``world-in`` lists
them: the sun's two bytes, the wheel's four, the battery's one and its
age's two, nine bytes where four packets would each carry their own. Until
an input has reported, its default goes in its place, which ``defaults``
gives: ``sun=65535, wheel=0, battery=255, battery_age=65535``. The
battery's charge runs from 0 to 100, so 255 says "never read" by being a
value no reading is, and so does 65535 for a sun angle and for the age; a
wheel at rest reads 0, so its default cannot be told from a reading. After
an input's first reading, the datum carries its latest, held until another
comes. Only ``housekeeping`` is drawn into the gateway node; it arrives at
``ground_base`` plus its node id, ``127.0.0.13:5102``.

On the ground the datum is ``housekeeping``'s, as any node's datum is its
own: the configuration's own XTCE describes it, member by member, and tcs-moc
shows it in ``housekeeping``'s panel the same way, ``sun=21509 wheel=-7
battery=85 battery_age=1``, as many as the panel has room for, and all of
them, a member to a line, in its ``Configuration``. A ``Query`` asks
``housekeeping``
``QUERY_CONSOLIDATOR`` too, and its ``Configuration`` then says how many
datums it has sent, by trigger, and how often each input went in new, held
and with its default -- the battery, slowest, most often held.
``tcs-verify --summary`` lists the layout: the sun at offset 0, two bytes,
the wheel at 2, four, the battery at 6, one, and its age at 7, two, each
with its default.

``make -C examples run-consolidator`` runs tcs-moc on the example, which starts
tcspecial and tcs-sim, tcs-sim playing the sensors.
``tcspecial/tests/consolidator.rs`` flies it, with its sockets moved to ports
nothing holds, and runs ``battery_age.py`` with Python 3: a datum with only
the sun reported carries the others' defaults, the age's among them, one
with all three carries all three and an age of a second or two, and a later
one in which only the sun is new carries the other two held, and an age
that has grown. A second test there is the ground in C instead:
``tcsmoc-c/examples/consolidator-station.c``, built as C and as C++, hears
the beacon, connects, and prints each datum as ``input=value`` text, which
must carry the three readings and the age.

The wave example
----------------
.. figure:: ../examples/wave/wave.svg
   :alt: The wave example: two compute nodes, pattern and heartbeat, each a
         rectangular_wave that takes nothing, each driving a network device
         by its moc-out: pattern drives scope, at 127.0.0.44:8002, and
         heartbeat drives lamp, at 127.0.0.44:8001, both simulated by
         tcs-sim. pattern is drawn as a trapezoid wave and heartbeat as a
         square one.
   :width: 100%

   ``examples/wave``: two function generators, driving two devices.

Its configuration, printed by tcs-cfge:
`wave.pdf <../examples/wave/wave.pdf>`__.

A ``rectangular_wave`` computation is a function generator aboard: it takes
nothing, and sends a whole number that moves between two states on a
schedule of its own. It is what a device, such as a lamp
or an instrument, is driven with when a known signal is wanted aboard,
and it runs under every ``simulate`` setting, a computation being neither
simulated nor real. Its settings are a function generator's, as IEEE Std
181 names them:

``high_state`` and ``low_state``
   The two values it moves between, whole numbers its ``type-out`` holds,
   the high no less than the low. ``type-out`` is ``boolean``, ``u8``,
   ``u16``, ``u32`` or ``u64``; a ``boolean`` is the one-bit wave, its
   states ``1`` and ``0``.
``period``
   One full cycle, such as ``2 s``.
``pulse_duration`` or ``duty_factor``
   How long it is high in each cycle, one or the other and never both: the
   pulse duration as a length of time, measured from halfway up the rising
   edge to halfway down the falling one; the duty factor as the share of
   the period that is, a percentage with its sign, such as ``25 %``.
``rise_time`` and ``fall_time``
   How long each edge takes, ``0 s``, a square edge, where it says none. A
   ``boolean`` has square edges only. Each edge has to fit: half of each
   lies inside the pulse and half outside it, so the two halves together
   may not be longer than the time high or the time low.
``phase``
   Where in the cycle it starts, in degrees from where the rising edge crosses
   halfway between the states, such as ``90 deg``: at least 0 and less than
   360, and ``0 deg`` where it says none.
``polling_interval``
   How often it is polled, each read sending the value for that moment.
   Required, unless the node is in a group, whose interval it then has.

On an edge, the value is the nearest whole number to the straight line
between the two states. Its time is counted on the vehicle's monotonic clock
from when tcspecial opened it, so a wave starts at its ``phase`` each time
tcspecial starts, and nothing the ground sends moves it. It has one
terminal, ``moc-out``, and drives a device as a command from the ground
would; a link to it, or from any other terminal of it, is refused where it
is written.

The example has two. ``pattern`` is a ``u16`` that climbs from 100 to 4000
over 100 ms, holds, falls back over 100 ms and rests, once every 2 s and high
a quarter of the time, starting 90 degrees into its cycle; read every 50 ms,
it gives ``scope`` each edge as a ramp of two values. ``heartbeat`` is a
``boolean`` that is true for 500 ms of every second, read every 250 ms,
flashing ``lamp``. The two devices are UDP sockets, ``127.0.0.44:8002`` and
``127.0.0.44:8001``, which tcs-sim makes, each panel showing the last value
that reached it and counting them. Nothing is sent to the ground, so the example has no gateway node.

``make -C examples run-wave`` runs tcs-moc on the example, which starts
tcspecial and tcs-sim.

The fprime example
------------------
.. figure:: ../examples/fprime/fprime.svg
   :alt: The fprime example: the thermometer's readings go to fsw, a
         gateway_fprime node, and to zone_temp, a to_kelvin compute node
         whose temperatures go to fsw too and to heater_wanted, a thermostat
         compute node whose decisions go to fsw, and all three on to the F´
         deployment's TcsBridge component at bridge_base plus the sender's
         node id; a command from the bridge goes up to fsw and on to the
         heater.
   :width: 100%

   ``examples/fprime``: a vehicle that answers to an F´ flight computer.

Its configuration, printed by tcs-cfge:
`fprime.pdf <../examples/fprime/fprime.pdf>`__.

The vehicle answers to an F´ flight computer rather than to the ground, so the
``tcspecial`` section says ``gateway: "fprime"`` and the one gateway node,
``fsw``, is a ``gateway_fprime``. Its far end is a component of the F´
deployment, ``TcsBridge``, built on tcsmoc-c: as far as tcspecial can tell
it is a ground station, so every link is the radio's, UDP in the radio's
protocol, and everything in the ``tcspecial`` section is written as it is for a
radio.

What differs is the gateway node. Where a gateway node says where the ground
station is as ``ground_base``, a ``gateway_fprime`` node says where the bridge
is as ``bridge_base``, counted on the same way: the ``thermometer``, node id
3, reports to ``127.0.0.17:9703``. It also states ``fprime_id_base``, the first
of the F´ IDs the bridge gives what arrives, counted on by the same node id
-- the thermometer's readings are F´ channel ``0x3003`` -- which the bridge's
model is made from and nothing aboard reads. A command the bridge sends up to
``fsw``, which binds ``127.0.0.18:9600``, leaves it by its ``moc-out`` for
the ``heater``.

The thermometer's readings go to ``zone_temp`` too, a ``to_kelvin`` compute
node that makes each a temperature, and that goes to ``fsw`` as well: device
id 4, ``127.0.0.17:9704``, channel ``0x3004``. In the simulator file the
thermometer reports a zone of the physical model, in the encoding ``zone_temp``
reads back, and tcs-sim's heater switches a heater warming it, so that what the
flight computer sends the heater shows in the temperature it reads.

``zone_temp``'s temperatures go on to ``heater_wanted``, a ``thermostat``
compute node -- on below 283.65 K, off above 284.65 K -- whose decisions go
to ``fsw``: node id 2, ``127.0.0.17:9702``, channel ``0x3002``. It is
advice and drives nothing, the heater being the flight computer's to drive,
and it shows the bridge a node that sends decisions.

``make -C examples run-fprime`` runs tcs-moc on the example, which starts
tcspecial and tcs-sim; tcs-moc plays the bridge's part, the two speaking the one
protocol. ``tcspecial/tests/fprime.rs`` flies it, with its sockets moved to
ports nothing holds: a reading reaches the bridge as it is and as a
temperature, and a command from the bridge reaches the heater. Every port the example uses is in the nine
thousands, which no other example uses.

The F´ bridge
^^^^^^^^^^^^^

The bridge itself is in ``fprime/``: ``TcsBridge``, an F´ component built on
tcsmoc-c, and ``BridgeTest``, an F´ deployment it is tested in. F´'s own
tools build them, not cargo, from an F´ checkout (v4.4.1 or later) and a Python
environment holding F´'s tools, ``fprime-util`` among them:

.. code-block:: console

   $ make fprime-build FPRIME_FRAMEWORK=$HOME/fprime FPRIME_VENV=$HOME/fprime-venv
   $ make fprime-test FPRIME_FRAMEWORK=$HOME/fprime FPRIME_VENV=$HOME/fprime-venv

Left out, the two are looked for in ``fprime-scratch``, beside the checkout,
as ``fprime`` and ``venv``; ``FPRIME_SCRATCH`` names another such directory.
Beside the checkout means beside the main checkout, which git finds, so a
worktree of the tree looks in the same place (``beside.mk``).
``make help`` in ``fprime/`` says the rest.

A command's text is at most 64 characters in this deployment, not F´'s
default of 40, so that ``RESTART_ARM`` and ``RESTART`` can carry a 64-digit
checksum and ``SEND_DATA`` a whole datum: ``fprime/config-overrides/`` holds
the project's copy of F´'s ``FpConstants.fpp`` with
``FW_CMD_STRING_MAX_SIZE`` raised, which replaces F´'s own in the build. A
deployment the bridge is put into gives the same override.

Which channels the bridge has is the configuration's, and is never written by
hand. ``fprime-build`` writes the bridge's model from ``FPRIME_CONFIG``, the
fprime example unless told otherwise, with

.. code-block:: console

   $ tcs-verify --fprime-model=fprime/Tcs/TcsBridge/model examples/fprime/fprime.ytcs

which checks the configuration first and writes nothing from one with errors.
Each node drawn into the ``gateway_fprime`` node is a channel named after it,
at ``fprime_id_base`` plus its node id -- ``thermometer``, ``0x3003`` --
of the type the node states it sends. A node that sends a value type --
``to_kelvin``, a ``to_value``, ``vote`` or ``process`` -- has an ``F64``
channel in that node's unit, formatted with it -- ``zone_temp``, ``0x3004``,
in kelvin -- and a datum from it that is not a value goes to no channel, is
counted in ``DataNotValues`` and is said in a ``NotAValue`` event. A node
that sends a ``boolean`` -- a thermostat whose ``type-out`` is one -- has a
``bool`` channel, true for on -- ``heater_wanted``, ``0x3002`` -- and a datum
from it that is not the one byte 1 or 0 goes to no channel, is counted in
``DataNotDecisions`` and is said in a ``NotADecision`` event. A thermostat
sends the ground only a change of decision, so its channel shows what was
last decided while the bridge was matched. A node that sends a whole number
-- a sensor's reading, what a set of GPIO lines is -- has a channel of that
type, ``U8`` to ``I64`` -- ``thermometer``, ``0x3003``, an ``I16`` -- and a
datum from it that is not one of its type's width goes to no channel, is
counted in ``DataNotWholes`` and is said in a ``NotAWhole`` event. A node
that sends an ``f32`` or an ``f64`` -- a slider's setting, say -- has an
``F32`` or an ``F64`` channel, and a datum from it that is not one of its
type's width goes to no channel, is counted in ``DataNotFloats`` and is said
in a ``NotAFloat`` event. A node that sends a ``string`` has a string channel
of up to 64 bytes; a datum from it that is not UTF-8 within its
``string(<most>)`` goes to no channel, is counted in ``DataNotStrings`` and
is said in a ``NotAString`` event, and longer text is cut where a character
starts, counted in ``DataCutShort`` and said in a ``DatumCutShort`` event. A
node that sends a structure has a struct channel of its own, a member for
each field, each of the type its field's own channel would be; a datum that
is not the structure's width goes to no channel, is counted in
``DataNotStructures`` and is said in a ``NotAStructure`` event, and a
``boolean`` field that is not 1 or 0 is counted and said as a decision that
is not one. Every
other node's channel, one that sends ``bytes``, holds a datum's length and its first 64 bytes. A node
drawn into it
must be
named as F´ names things, with letters, digits and underscores, and every
program that checks a configuration refuses one that is not, as it refuses
two ``gateway_fprime`` nodes whose F´ IDs overlap. The bridge's own channels
follow every node id: ``BeaconStage``, ``RestartFlag``,
``ListeningMatched``, ``CommandingMatched``, ``PacketsReceived``,
``PacketsProcessed``, ``PacketsMalformed``, ``PacketsMismatched``,
``DataCutShort``, ``DataNotValues``, ``DataNotDecisions``,
``DataNotWholes``, ``DataNotFloats``, ``DataNotStrings``,
``DataNotStructures``, ``MemoryMapped``, ``MemoryResident``,
``MemoryLocked`` and ``MemoryLockLimit``, which ``QUERY_THREADS`` fills,
``VehicleMemoryLocked`` and ``AskStatus``, the beacon's memory and status
flags, and ``SegsendStatus``, ``SignalsStatus`` and ``NodesStatus``,
which ``QUERY_STATUS`` fills.

The bridge is built for that configuration and runs on no other: given
another, it says so in a ``ModelDiffers`` event and does nothing. It sends
CONNECT itself, once for each beacon heard while it is unmatched, and says
``Matched`` when the vehicle answers with the configuration's checksum, or
``ConfigurationDiffers`` when it does not. Its commands are ``PING``, and
``START_NODE``, ``STOP_NODE`` and ``QUERY_NODE``, each given a node's name;
each is answered as tcspecial answers it, with an event saying what tcspecial
said: ``QUERY_NODE``'s, ``NodeQueried``, whether the node is running and
what became of its thread. ``RESTART_ARM`` and ``RESTART`` take a key and a target, the checksum
of the configuration to restart onto as tcs-verify prints it, 64 hex digits
of SHA-256, or nothing for this one's; the vehicle's answer is a ``RestartAnswered`` event, and after a
restart the bridge connects to the start that comes back by itself, saying
``Matched`` again. ``QUERY_THREADS`` asks how much memory tcspecial has and
how deep each of its threads has been into its stack: the memory goes to the
four ``Memory`` channels and a ``MemoryQueried`` event, and the thread that
has used the most of its stack, as a share of what it was given, to a
``FullestThread`` event. One event rather than one for each thread, so that a
vehicle of many threads does not fill the deployment's event queue; every
thread is seen from tcs-moc or the memusage example. ``QUERY_STATUS``,
sent when ``AskStatus`` says to, asks what is wrong beside the nodes:
the error numbers of segsend, of the signals thread and of the nodes'
threads go to ``SegsendStatus``, ``SignalsStatus`` and ``NodesStatus``,
and each with its name and meaning to a ``StatusQueried`` event of its own
-- ``segsend 1 (NotFound): the program is not there`` for a vehicle
without it. ``SEND_DATA`` sends its text up to the gateway node, which leaves it
by its ``moc-out`` links -- ``SEND_DATA 1`` turns the example's heater on,
and ``SEND_DATA 0`` off -- and is said in a ``DataSent`` event; it goes only
while the bridge is matched for commanding, and is refused before, as every
command but CONNECT and the restarts is. What the vehicle's beacon says is
the ``BeaconSaid`` event, each time it changes.

In a deployment of your own, give the instance the base ID the model states,
and the configuration it was built for as it is set up:

.. code-block:: text

   instance tcsBridge: Tcs.TcsBridge base id Tcs.TcsBridge.ID_BASE \
     queue size 10 stack size 2 * 1024 * 1024 priority 30

and ``tcsBridge.configure("<configuration>")`` before the tasks start, with
its ``schedIn`` on a rate group: each tick takes what has arrived and writes
the channels. ``fprime/BridgeTest`` is a deployment that does all of that.

``fprime-test`` starts tcs-sim on the fprime example with every device sending
(``tcs-sim --sending``), waits for it, starts tcspecial and F´'s ground system,
and runs the tests in ``fprime/BridgeTest/test``, which start ``BridgeTest``
and hold it to connecting and matching, hearing beacons, a simulated reading
arriving as the thermometer's channel and as ``zone_temp``'s temperature, a
``PING`` answered, a node stopped and
started again, ``SEND_DATA 1`` warming the zone until ``zone_temp`` climbs
and ``heater_wanted`` says off,
an unknown node refused unsent, a restart onto a configuration the vehicle
does not hold refused, a plain restart taken and the start that comes back
matched again, and stopping cleanly. tcs-sim's
window is open while it runs. What a run leaves -- each program's log, and
F´'s ground system's -- is in ``fprime/build-test``. F´'s ground system
listens on TCP port 50000.

The cfs example
---------------
.. figure:: ../examples/cfs/cfs.svg
   :alt: The cfs example: the thermometer's readings go to fsw, a gateway_cfs
         node, and are published on the cFS software bus as fsw's tlm_base
         plus the thermometer's node id; a command the bus publishes as
         fsw's cmd_msgid goes to fsw and on to the heater.
   :width: 100%

   ``examples/cfs``: a vehicle that answers to a cFS flight computer.

Its configuration, printed by tcs-cfge:
`cfs.pdf <../examples/cfs/cfs.pdf>`__.

The vehicle answers to a cFS flight computer rather than to the ground, so the
``tcspecial`` section says ``gateway: "cfs"`` and the one gateway node,
``fsw``, is a ``gateway_cfs``. tcspecial joins the computer's software bus as
one more peer of its Software Bus Network, SBN, over SBN's UDP protocol
module, and nothing has to be built into the cFS side for it: the mission adds
tcspecial to its SBN table and allots it a block of message IDs.

Everything the vehicle takes and sends crosses that one link, as cFS packets
told apart by message ID, so the ``tcspecial`` section has no sockets for
commands, beacons or telemetry. It states the peer once, under ``sbn``, and a
message ID or a base where a radio's configuration has a socket:

.. code-block:: yaml

   tcspecial:
     gateway: "cfs"
     sbn:
       release: "v7.0.1"
       ident: "3b339a5e0f686cef822a5d6ea95004222ab7af33"
       spacecraft_id: "0x42"
       processor_id: "2"
       local: "127.0.0.12:8634"
       peer: "127.0.0.1:2234"
       peer_processor_id: "1"
       max_message: "32768"
     msgid_range: { first: "0x4200", last: "0x42FF" }
     tcs_cmd: { cmd_msgid: "0x4280", response_msgid: "0x4200" }
     device_command: { cmd_base: "0x4290", response_base: "0x4210" }
     device_telemetry: { tlm_base: "0x4220" }
     beacon: { default_interval: "5 s", reset_interval: "1 s",
               tlm_msgid: "0x4201" }
     cfe_time: { epoch: "1980-01-01T00:00:00", scale: "tai",
                 leap_seconds: "37" }

- ``sbn.release`` is the SBN release the cFS side was built from, and must be
  one this build speaks -- v7.0.1 -- because the release decides the layout
  of every message. ``sbn.ident`` is the 40-digit hash SBN prints in its
  start-up event on the cFS side: tcspecial puts it in every subscription,
  and SBN refuses a subscription that carries another, so a wrong one is a
  link that connects and carries nothing. For SBN v7.0.1 checked out by git
  it is ``3b339a5e0f686cef822a5d6ea95004222ab7af33``, which the example
  gives. git fills the hash in as it checks SBN out; an SBN built from an
  archive or a copy instead has no hash in it, and cannot be matched: build
  the cFS side from a git checkout of SBN.
- ``sbn.local`` is where tcspecial binds and ``sbn.peer`` where the cFS side's
  SBN listens; ``spacecraft_id``, ``processor_id`` and ``peer_processor_id``
  are the numbers SBN tells peers apart by, and tcspecial's processor ID may
  not be the peer's. ``sbn.max_message`` is the cFS build's
  ``CFE_MISSION_SB_MAX_SB_MSG_SIZE``: a node that could produce more than
  that, with a cFS packet's sixteen bytes of headers, is refused.
- ``msgid_range`` is the block the mission allotted tcspecial. Every message
  ID the configuration states, or counts to from a base, must lie in it, be
  used once, and be a command's (``0x80`` set) where tcspecial takes it and
  telemetry's (``0x80`` clear) where it publishes it; tcs-verify says which
  one is not, and why. The cFS side must accept every ID in the block:
  cFE refuses one above ``CFE_PLATFORM_SB_HIGHEST_VALID_MSGID``, which is
  ``0x1FFF`` unless the build raises it, so for ``0x4200`` to ``0x42FF`` it
  must be raised to at least ``0x42FF``. Otherwise SBN cannot subscribe for
  tcspecial, nothing tcspecial publishes is delivered, and only an event on
  the cFS side says why.
- Commands about the spacecraft are published for tcspecial as
  ``tcs_cmd.cmd_msgid`` and answered as ``tcs_cmd.response_msgid``. A command
  about node *k* is published as ``device_command.cmd_base`` plus *k* and
  answered as ``response_base`` plus *k*. A device nothing in the drawing
  touches is published as ``device_telemetry.tlm_base`` plus its id, and the
  beacon as ``beacon.tlm_msgid``.
- ``cfe_time`` copies how the cFS build counts time -- its epoch, and ``tai``
  or ``utc`` -- with ``leap_seconds``, TAI less UTC, where the scale is TAI.
  Every telemetry packet is stamped in it.

.. warning::
   The cFS side's SBN table must list tcspecial with the same spacecraft ID,
   processor ID and address that ``sbn.spacecraft_id``, ``sbn.processor_id``
   and ``sbn.local`` give it, and must be the side at ``sbn.peer`` with
   ``sbn.peer_processor_id``. Nothing on this side can check that table: a
   mismatch is a vehicle that announces itself to a bus that does not answer,
   or whose every datagram is refused as from a stranger, with nothing in
   tcs-verify's report to say so. Check the two against each other whenever
   either changes.

The gateway node says where what is drawn into it is published, ``tlm_base``,
counted on by each source's node id: the ``thermometer``, node id 2, is
published as ``0x4242``. It has no address, and one written on it is refused:
it is reached through the peer. A command the bus publishes as its
``cmd_msgid``, ``0x4281``, is taken by ``fsw`` and leaves it by its
``moc-out`` for the ``heater``; ``cmd_msgid`` is required where a line or
a command binding leaves the node.

Each tcspecial packet is wrapped in a cFS packet as it goes -- the CCSDS
primary header, cFS's extended header, and for a command a function code (the
tcspecial command code) and a checksum, for telemetry a time -- and nothing in
the configuration says how. A command whose checksum is wrong, whose function
code is not its code, or that is not one whole cFS command is not answered,
not acted on, and is logged and counted as malformed. The cFS side must be
built with ``MISSION_INCLUDE_CCSDSEXT_HEADER`` and ``MISSION_MSGID_V2``, the
two cFE settings the framing and the message IDs are read by.

tcspecial speaks first: it announces itself to ``sbn.peer`` once a second
until it is answered, sends SBN's protocol version and its subscriptions once
it is, and publishes only what the peer has subscribed to and only once the
peer's protocol version has been checked. It sends a heartbeat after five
seconds of sending nothing, and a peer silent for ten seconds is disconnected
and announced to again. A peer of another protocol version, or one whose
subscriptions carry another ident, is refused and disconnected, and the
refusal is logged with what was expected and what arrived each time it
connects again.

``make -C examples run-cfs`` runs tcs-moc on the example as
``run-fprime`` does on its own. tcs-sim simulates the cFS side as well as
the devices: it binds ``sbn.peer`` and is the software bus, with the
vehicle and tcs-moc both its peers, so tcs-moc's beacon light, its panels and
its commands work as they do for a vehicle on the radio. tcs-moc joins as
processor 3, one more than the larger of ``processor_id`` and
``peer_processor_id``, and needs nothing more in the file. Everything built
on tcsmoc -- the C/C++ library included -- does the same with no change to
the station.

Two things follow. tcs-sim simulates the cFS side whenever it runs on a
configuration that answers to cFS, so it is not run beside a real cFS, which
would be holding ``sbn.peer`` itself; tcs-sim says so and stops if it finds
the address taken. And a ground station can join only the simulated cFS
side: SBN on a
real cFS never sends one peer what another published, so behind a real cFS
the vehicle is commanded from that cFS's own ground system, under the
message IDs above.

``tcspecial/tests/cfs.rs`` flies the example against a test that plays
the cFS side's SBN: tcspecial subscribes, the beacon and a reading are
published, a CONNECT and a node command are answered under their answer IDs,
a command whose checksum is wrong is not, and a command for ``fsw`` reaches
the heater. ``tcspecial/tests/cfs_ground.rs`` commands it from tcsmoc
through the simulated cFS side. The devices' ports are in the eighty-six
hundreds,
which no other example uses.

``make cfs-test`` flies the example against a real cFS. It builds cFS with
SBN v7.0.1 and its UDP module in ``CFS_SCRATCH`` (by default
``cfs-scratch``, beside the checkout, as ``fprime-scratch`` is) from a cFS
checkout, ``CFS_PRISTINE``, and a git
checkout of SBN, ``SBN_SRC``, and installs nothing; the first build fetches
the cFS checkout's submodules at the commits it pins. It then starts that
cFS and tcspecial, and ``tcspecial/tests/cfs_flight.rs`` commands the vehicle
from the cFS's own ground, through CI_LAB and TO_LAB: the beacon, a CONNECT,
a reading, a command for ``fsw`` and a node command each cross SBN. It binds
fixed ports -- 2234, 8634, 8601, 8602, 1234 and 1235 -- and holds the lock
``TCS_PORTS_LOCK`` names while it runs, so that it does not meet another run
on them. ``cfs/defs`` is what that cFS is configured with, and shows what a
mission's own needs: tcspecial in its SBN peer table, the extended header,
the version 2 mapping with cFE's own topics mapped onto it, and a highest
message ID above the block allotted tcspecial.

The can example
---------------
.. figure:: ../examples/can/can.svg
   :alt: The can example: an ODrive S1's Heartbeat frames, carrying 0x121 on
         the kernel's virtual CAN bus vcan0, are read by motor_status and go
         to gateway, a gateway_radio node, and down to the MOC; a command the
         MOC sends up to gateway leaves it for motor_command, which puts it on
         the bus as a Set_Axis_State frame carrying 0x127.
   :width: 100%

   ``examples/can``: a motor controller on a CAN bus.

Its configuration, printed by tcs-cfge:
`can.pdf <../examples/can/can.pdf>`__.

A motor controller, an ODrive S1, on the CAN bus ``vcan0``. It speaks
ODrive's CANSimple protocol as node 9, where a frame's identifier is the node
times 32 plus the message's command, so it sends its Heartbeat (command
``0x01``) in frames carrying ``0x121`` and takes Set_Axis_State (command
``0x07``) in frames carrying ``0x127``. Two identifiers make two devices: each opens a socket of its own
on the bus, filtered to its identifier, so ``motor_status`` hears the
Heartbeats and nothing else, and ``motor_command`` hears nothing it has not sent.
Each Heartbeat's eight bytes go by ``motor_status``'s ``world-out`` to the
gateway node ``gateway`` and down to the MOC at ``ground_base`` plus its
node id, ``127.0.0.9:3702``. What the ground sends up to ``gateway``, which
binds ``127.0.0.10:3600``, leaves it by its ``moc-out`` for
``motor_command`` and goes out as one frame: Set_Axis_State's state, a
four-byte little-endian number, 8 to run the motor under closed-loop control
and 1 to stop it. ODrive's numbers are little endian, so both devices pass
their frames' bytes as they are, untyped.

``vcan0`` is the kernel's virtual bus, which ``sudo
../tcs-helpers/bin/mk-kernel-dummies --on-this-host`` makes; on a vehicle the
interface is the controller's, such as ``can0``, and nothing else changes.
``make -C examples run-can`` runs tcs-moc on the example, with tcs-sim on the
bus as the motor. ``tcspecial/tests/kernel-dummies.rs`` flies it with the test
as the motor. Every port the example uses is in the thirty-two to thirty-seven
hundreds, ending in 00 or 10, which no other example uses.

The gpio example
----------------
.. figure:: ../examples/gpio/gpio.svg
   :alt: The gpio example: each edge on line 0 of a gpio-sim chip is read by
         switch as a record and goes to ground, a gateway_radio node, and down
         to the MOC; a 1 or 0 the MOC sends up to ground leaves it for lamp,
         which drives line 1 to it.
   :width: 100%

   ``examples/gpio``: a switch read, and a lamp driven.

Its configuration, printed by tcs-cfge:
`gpio.pdf <../examples/gpio/gpio.pdf>`__.

Two lines of one chip, each a device of its own because one is read and the
other driven, and a device's lines all go one way. ``switch`` watches line 0,
the output of a TI DRV5032 Hall switch, which is low while a magnet is near
it -- a lid shut, say -- and twice a second reports it, as the ``u8`` the
line is bit 0 of, by its ``world-out`` to ``gateway`` and down to the MOC at
``127.0.0.19:3722``. ``lamp`` drives line 1, the ON input of a TI TPS22918
load switch that powers the lamp: what the ground sends up to
``127.0.0.20:3620`` leaves ``gateway`` by its ``moc-out`` for it, the ``u8`` 1
lighting the lamp and 0 putting it out.

The chip is one of the kernel's ``gpio-sim``, which ``sudo
../tcs-helpers/bin/mk-kernel-dummies --on-this-host`` makes. The configuration
names ``/dev/gpiochip1``, which is what that chip is on a host with one chip of
its own; the number is given as chips appear, so a host with another number
writes the one the script printed. ``make -C examples run-gpio`` runs tcs-moc on
the example, with tcs-sim pulling the switch's line every second and counting
the lamp's changes. ``tcspecial/tests/kernel-dummies.rs`` flies it, pulling and
reading the lines itself. Every port is in the thirty-two to thirty-seven
hundreds, ending in 20 or 30.

The i2c example
---------------
.. figure:: ../examples/i2c/i2c.svg
   :alt: The i2c example: two chips on the kernel's i2c-stub bus. monitor, a
         TI INA226, is read for its bus voltage and it goes to gateway, a
         gateway_radio node, and down to the MOC; sensor, a TI TMP117, is
         read for its temperature, which kelvin turns into kelvin for
         gateway and the MOC.
   :width: 100%

   ``examples/i2c``: a power monitor and a temperature sensor on one bus.

Its configuration, printed by tcs-cfge:
`i2c.pdf <../examples/i2c/i2c.pdf>`__.

Two chips on one bus, each a device of its own, told apart by their
addresses. ``monitor``, an ``i2c``, is a TI INA226 power monitor at ``0x40``,
read register by register: each time tcspecial opens it, it writes the
configuration register its ``setup`` names and reads it back, and twice a
second it reads the bus voltage register, whose two bytes go by its
``world-out`` to ``gateway`` and down to the MOC at ``127.0.0.45:3762``.
``sensor``, an ``i2c_tmass``, is a TI TMP117 temperature sensor at ``0x48``,
read once a second as a stream of two bytes; ``kelvin``, a ``to_kelvin``
node, turns its count into kelvin, which goes to ``gateway`` and down to the
MOC at ``127.0.0.45:3761``. Nothing goes up: neither chip is commanded.

The bus is the kernel's ``i2c-stub``, which ``sudo
../tcs-helpers/bin/mk-kernel-dummies --on-this-host i2c`` makes, with chips at
``0x40``, ``0x48`` and ``0x49``: an adapter whose chips are banks of registers
in memory. tcs-sim writes them from what the simulator file joins each chip to
-- a battery for the monitor, a thermal mass for the sensor -- and tcspecial
reads them. The configuration names ``/dev/i2c-1``, which is what the stub is
on a host with one bus of its own; write the number the script printed.
``make -C examples run-i2c`` runs tcs-moc on the example, and
``tcspecial/tests/kernel-dummies.rs`` flies it, writing and reading the chips'
registers itself, and ``tcspecial/tests/simulated-devices.rs`` flies its
sensor at a ``sim_address``. tcs-sim's own half, the monitor's registers as it
writes them, is tested in the same virtual machine by a test of its own,
beside its I2C simulation. Every port is in the thirty-two to thirty-seven hundreds,
ending in 60 or 70.

The iio example
---------------
.. figure:: ../examples/iio/iio.svg
   :alt: The iio example: the buffer of an iio_dummy sensor, filled by a
         software trigger, is read by sensor, and its sample sets go to
         ground, a gateway_radio node, and down to the MOC.
   :width: 100%

   ``examples/iio``: a sensor's sample buffer.

Its configuration, printed by tcs-cfge:
`iio.pdf <../examples/iio/iio.pdf>`__.

A sensor's buffer, which hands over whole sample sets as they are taken.
``sensor`` reads it and each read's sets go by its ``world-out`` to
``gateway`` and down to the MOC at ``127.0.0.21:3741``. Nothing goes up: a
buffer is read and never written, so ``gateway`` has no ``moc-out``. Which
channels are in a set and how often one is taken are the sensor's settings,
made in ``sysfs`` by whoever brings it up, and nothing in the configuration.

This example is what the ``iio`` type's test flies: see `An IIO Device`_.
The sensor is one of the kernel's ``iio_dummy``, which ``sudo
../tcs-helpers/bin/mk-kernel-dummies --on-this-host iio`` makes where the
kernel's has a buffer, its buffer filled by a timer, so the dummy device is the
whole of it and tcs-sim makes nothing. The configuration names
``/dev/iio:device1``, which is what the dummy is on a host with one sensor of
its own; write the number the script printed. ``make -C examples run-iio`` runs
tcs-moc on the example, and ``tcspecial/tests/kernel-dummies.rs`` is written to
fly it, checking that what arrives is whole sample sets. Every port is in the
thirty-two to thirty-seven hundreds, ending in 40 or 50.

Troubleshooting
===============

Each entry starts with what you see, and says what it means and what to
do. Errors in a configuration are tcs-verify's to explain: run
``tcs-verify`` on the configuration, which gives every problem with its
file and line (see the `tcs-verify manual <tcs-verify.html>`__).

When installing
---------------

``tcsx: command not found``, and the same for the other programs
    The shell was started before the packages were installed, so
    ``/opt/tcs/bin`` isn't on its path. Log out and in again, or run
    ``export PATH=/opt/tcs/bin:$PATH``. sudo, cron and systemd never see
    it: see `Programs everywhere, not only in a login shell`_.

The installer refuses the packages, naming glibc or ``libc6``
    The system is older than the packages are built for: they need glibc
    2.35 or later. Run them in the test container instead, as `Trying the
    packages in a container`_ says.

When running the examples
-------------------------

``tcsx: no example NAME: tcsx lists them``
    There is no example of that name. Run ``tcsx`` alone for the list.

``running unlocked: its memory cannot be locked into RAM``
    tcspecial couldn't lock its memory, because the limit on what it may
    lock is smaller than it needs, and it runs on without the lock. The
    message says the limit and how much is mapped. On a desk, give
    ``--no-memlock`` (``tcsx --no-memlock NAME``) to leave the lock out
    and the message with it; on a vehicle, raise the limit, as `Locking
    memory`_ says.

tcs-moc's window stays at ``Disconnected``
    A vehicle sends nothing down until a ground station has connected
    with the configuration it is running. Press ``Connect``.

``tcs-moc: what was found cannot be shown in a window: Could not initialize backend.``
    followed by ``neither WAYLAND_DISPLAY nor WAYLAND_SOCKET nor DISPLAY
    is set``. The windowed programs -- tcs-moc, tcs-sim and tcs-cfge --
    need a desktop: run them from a terminal on one.

``can (needs the kernel's dummy devices)``, in ``tcsx``'s list
    The ``can``, ``gpio``, ``i2c`` and ``iio`` examples run against devices the
    kernel makes, and refuse to start without them, saying, for ``can``,
    ``there is no network interface called vcan0``. Make them, as root,
    with ``mk-kernel-dummies`` from a tcs-helpers checkout, which is never
    installed: ``sudo ../tcs-helpers/bin/mk-kernel-dummies --on-this-host
    can``, or ``all``, from the tcspecial checkout. See `Making Them on This
    Machine`_.

``tcsx: ...: YAMCS_HOME: parameter not set``
    from ``tcsx lander``, ``ping-yamcs``, ``thermostat-yamcs`` or
    ``memusage``, with the 0.4.0 packages. ``tcsx`` 0.4.0 stops when
    ``YAMCS_HOME`` isn't set, instead of fetching Yamcs. Set it empty, and
    it fetches Yamcs as it should: ``YAMCS_HOME= tcsx --no-memlock
    lander``. Releases after 0.4.0 don't need this.

``Yamcs stopped: see /tmp/ping-yamcs/yamcs.log``
    from ``tcsx lander``, ``ping-yamcs``, ``thermostat-yamcs`` or
    ``memusage``. Yamcs, the ground system they run, ended. Read the end
    of the log it names. ``exec: java: not found`` there means there is no
    Java runtime: install ``default-jre-headless`` on Ubuntu or Debian,
    ``java-25-openjdk-headless`` on Fedora.

When running tcspecial
----------------------

``FILE: error: cannot be opened: No such file or directory``
    then ``FILE: not started``. tcspecial was given a configuration that
    isn't there, or one it may not read. Check the path.

``FILE:1: error: Configuration error: INCLUDED: cannot be opened``
    The configuration includes a file that isn't there: ``INCLUDED`` is the
    missing one. An included file is found from the directory of the file
    that includes it, so check the ``path`` of the ``include`` entry that
    names it.

``the telemetry log directory, DIR, does not exist``
    The configuration keeps a log, and its directory isn't there.
    tcspecial doesn't make it. Make it, or change ``log.directory`` in the
    configuration's ``tcspecial`` section. ``tcsx`` makes each example's
    for it, so this is met running tcspecial yourself.

``the state file FILE is held by another process``
    Another tcspecial is running with the same configuration, or one that
    names the same ``state_file``. Stop the other, or give each its own
    ``state_file``, as `More than one tcspecial on a vehicle`_ says.

``cannot listen on ADDRESS for the gateway UDP endpoint: address already in use``
    Something else holds that address and port: most often another
    tcspecial, or a tcs-moc that started one of its own. Stop it. A
    tcspecial or tcs-sim started by tcs-moc ends when tcs-moc does; one
    started some other way is left running, and ``ss -lunp`` shows what
    holds the port.

``... simulate: all allows only simulated and dummy devices``
    The simulator file says ``simulate: all``, and a device's endpoint is
    neither tcs-sim's nor one of the kernel's dummy devices. On a desk,
    point the device at a simulated or dummy device, as the message says;
    see `Simulated, Dummy or Real Devices: simulate`_.

``tcs-sim: FILE states simulate: none, or no mode``
    The simulator file says ``none``, the flight setting, or says nothing,
    which means the same. Under ``none`` every device is real, so tcs-sim
    has nothing to do. For a run on a desk, give ``simulate: all`` in the
    simulator file's ``tcspecial`` section, as every example's does.

Building from the Source
========================

Build TCSpecial yourself to work on it, to build a tcspecial with only
the device types a vehicle flies (see `Building tcspecial for a
vehicle`_), or where the packages don't serve.

Building and testing
--------------------

1. Clone this repository and the two checkouts every build needs beside
   it: `tcs-helpers <https://github.com/vomlehn/tcs-helpers>`__, the make
   rules and packaging scripts the TCS projects share, and `tcs-xtce
   <https://github.com/vomlehn/tcs-xtce>`__, whose generator wrote the
   link's codecs and whose checker holds the documentation's headers to
   the TCS rule. tcslog comes from crates.io, so it needs no checkout:

   .. code-block:: console

      $ git clone https://github.com/vomlehn/tcspecial.git
      $ git clone https://github.com/vomlehn/tcs-helpers.git
      $ git clone https://github.com/vomlehn/tcs-xtce.git
      $ cd tcspecial

2. Install the tools, as `The tools`_ below says:

   .. code-block:: console

      $ make install-tools

   It leaves out virtme-ng, QEMU, flex, bison and libelf-dev, which only
   the tests on the kernel's dummy devices need, unless you choose to run
   those tests: it asks, and says how to install them later (see `Only for
   the tests on dummy devices`_). If you will not run them, you need none
   of the five.

3. Build, test and check:

   .. code-block:: console

      $ make                 # build tcspecial, then run every test
      $ cargo build --workspace   # every program and library
      $ make test            # every test; tcs-sim's opens a window
      $ make check           # cargo check, clippy, rustfmt, and the rest

The rest of the targets, each described by ``make help``:

.. code-block:: console

   $ make buildmoc        # tcs-moc alone; buildsim, buildgui (tcs-cfge) too
   $ make test-all        # make check, then the whole TCS set as its
                          # checkouts stand, and each published crate
                          # built from its package
   $ make docs            # every page under docs/, with rst2html
   $ make embedded-docs   # the code's own documentation, into docs/api
   $ make runmocy         # run tcs-moc on example.ytcs, which starts
                          # tcspecial and tcs-sim; runmocx on example.xtcs
   $ make run             # run tcspecial alone
   $ make clean           # and make distclean

``make embedded-docs`` makes pages from the comments in the code, of public
items only and of no generated code: open ``docs/api/rust/doc/tcsmoc/index.html``
for a Rust crate, ``docs/api/c/html/index.html`` for ``tcsmoc-c.h``, and
``docs/api/python/tcsmoc.html`` or ``tcsprotocol.html`` for the Python. They
are never committed, so a checkout has them once it has run. ``make check``
refuses a comment that rustdoc or Doxygen warns of, such as one that links to
a private item.

The examples build and run from ``examples/``, as `its README
<../examples/index.html>`__ says.

The cFS and F´ sides are built from those projects' own trees, which this
one does not hold:

.. code-block:: console

   $ make fprime-build FPRIME_FRAMEWORK=$HOME/fprime FPRIME_VENV=$HOME/fprime-venv
   $ make fprime-test  FPRIME_FRAMEWORK=$HOME/fprime FPRIME_VENV=$HOME/fprime-venv
   $ make cfs-build CFS_PRISTINE=$HOME/cFS SBN_SRC=$HOME/sbn
   $ make cfs-test  CFS_PRISTINE=$HOME/cFS SBN_SRC=$HOME/sbn

The F´ side needs an F´ checkout, v4.4.1 or later, and a Python environment
holding F´'s tools; the cFS side a cFS checkout and a git checkout of SBN
v7.0.1. Left out, each is looked for beside this checkout: see `The fprime
example`_ and `The cfs example`_.

The other TCS projects are each built from their own checkout, beside
this one, as its README says: `tcs-xtce
<https://github.com/vomlehn/tcs-xtce#building>`__, `tcslog
<https://github.com/vomlehn/tcslog#building>`__, `tcslog-tools
<https://github.com/vomlehn/tcslog-tools#building>`__ and
`tcswebasm <https://github.com/vomlehn/tcswebasm>`__; tcs-helpers has
nothing to build.

The tools
---------

``make install-tools`` installs the tools that building, testing, checking,
documenting and packaging tcspecial need, with the system's own package manager
under sudo: apt-get on Debian and Ubuntu, dnf on Fedora and Red Hat's. It is
``bin/install-tools``, which a container, with nothing else installed, can run
as root. It says only what tcspecial needs: how that is installed is the same
for every TCS project, and comes from the tcs-helpers checkout beside this one,
so clone tcs-helpers first. Rust comes from rustup where rustup is there, and
otherwise from the system's packages. ``DRY_RUN=1`` shows the commands and runs
none, and ``PACKAGING=0`` leaves out lintian, rpmlint and the rest of what only
``make packages`` and ``make lint-packages`` need. What it cannot install it
says: a Rust older than 1.92, which Slint needs, a Python older than 3.11, which
tcs-helpers' checks need, and the two checkouts below.

.. code-block:: console

   $ make install-tools DRY_RUN=1
   $ make install-tools

Only for the tests on dummy devices
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

.. note::

   You need nothing in this part unless you will run the tests on the
   kernel's dummy devices. Building tcspecial, running the examples,
   ``cargo test``, ``make check`` and the rest of the tests need none of
   it. If you are not sure, you do not need it.

A dummy device is one the Linux kernel makes under a real device's name with
no hardware behind it: a virtual CAN bus, a GPIO chip, an I2C bus, an IIO
sensor. A few of tcspecial's tests fly it on them, with ``make
kernel-dummies-test``, making them in a throwaway virtual machine on a
kernel they build for it (see `Running the Tests on Dummy Devices`_). Those
tests need these, which ``make install-tools`` installs only where you have
chosen to run them, by ``kernel-dummies`` in
``~/.tcs/tcspecial/settings.yaml`` (see `The Setting for the Tests on Dummy
Devices`_). Where it leaves them out, it says so as it ends, and how to
install them later:

.. table:: What only the tests on dummy devices need installed

   +------------------------+----------------------+--------------------------+
   | What                   | Debian and Ubuntu    | Fedora and Red Hat's     |
   +========================+======================+==========================+
   | virtme-ng, which boots | ``virtme-ng``        | ``virtme-ng``            |
   | this machine's kernel  |                      |                          |
   | in a virtual machine   |                      |                          |
   +------------------------+----------------------+--------------------------+
   | QEMU, which it runs,   | ``qemu-system-x86``; | ``qemu-system-x86``;     |
   | for this machine's     | ``qemu-system-arm``  | ``qemu-system-aarch64``  |
   | processor              | on 64-bit Arm        | on 64-bit Arm            |
   +------------------------+----------------------+--------------------------+
   | What building the      | ``flex``, ``bison``, | ``flex``, ``bison``,     |
   | kernel needs, beside a | ``bc``,              | ``bc``,                  |
   | C compiler             | ``libelf-dev`` and   | ``elfutils-libelf-devel``|
   |                        | ``libssl-dev``       | and ``openssl-devel``    |
   +------------------------+----------------------+--------------------------+

To install them later, after skipping them:

.. code-block:: console

   $ make install-tools KERNEL_DUMMIES=on

or set ``kernel-dummies: on`` in ``~/.tcs/tcspecial/settings.yaml`` and run
``make install-tools`` again.

The virtual machine also needs ``/dev/kvm``, which no package gives you. A
desktop gives it to whoever is logged in at the machine's own screen, so
there is nothing to do; logged in another way, such as over ssh, you may not
be able to open it, and ``make install-tools`` says so, naming the group to
join -- usually ``kvm``:

.. code-block:: console

   $ sudo usermod -aG kvm $USER      # then log out and in again

tcs-xtce and tcslog have a ``make install-tools`` of their own, for what
each needs, since each is used without tcspecial as well.

``make install``
----------------

Building, installing and packaging from a checkout need two more checkouts
beside this one: `tcs-helpers <https://github.com/vomlehn/tcs-helpers>`__,
the packaging scripts and make rules the TCS projects share, and
`tcs-xtce <https://github.com/vomlehn/tcs-xtce>`__, whose generator,
``tcs-xtce``, wrote the link's codecs, which are committed, and whose
checker holds the documentation's headers to the TCS rule. ``make
tcs-helpers`` and ``make tcs-xtce`` check that they are there and at the
versions this tree needs, and the targets that use them do so first;
``make tcs-xtce`` also builds the generator in the tcs-xtce checkout, for
regenerating the codecs:

.. code-block:: console

   $ cd ..
   $ git clone https://github.com/vomlehn/tcs-helpers.git
   $ git clone https://github.com/vomlehn/tcs-xtce.git

``make install`` builds the packages, as whoever ran it, and installs those
of the kind this system takes with its usual installer, under sudo: apt-get
on Debian and Ubuntu, dnf on Fedora and Red Hat's, zypper on SUSE's, read
from ``/etc/os-release``. ``DRY_RUN=1`` has the installer show what it
would do and change nothing. ``make uninstall`` removes the packages the
same way, leaving the configuration and the state, which are the mission's.

``make install-files`` copies the files into place instead, under
``PREFIX``, ``/opt/tcs`` unless it is given another, from a build ``make
install-build`` made, so that nothing is built as root. ``DESTDIR`` is put
in front of every path, for staging, and is not part of any path a program
looks in. ``HOOKS=1`` installs the files outside the prefix as well, which
a developer's copy leaves alone unless asked. ``make install-tcspecial``,
``install-tcsmoc``, ``install-tcs-tools``, ``install-tcspecial-test``,
``install-tcspecial-doc`` and ``install-tcspecial-examples`` copy one
package. ``make uninstall-files``, with the same variables, takes away what
was copied.

.. code-block:: console

   $ make install DRY_RUN=1
   $ make install
   $ make install-build
   $ sudo make install-files HOOKS=1
   $ sudo ldconfig
   $ make install-files PREFIX=$HOME/tcs

Everything ``make install-files`` installs, and so everything in the packages,
is stripped: the programs and ``libtcsmoc-c.so.7`` with ``strip
--strip-unneeded``, which leaves what they need to be run and linked with, and
``libtcsmoc-c.a`` with ``strip --strip-debug``, which keeps the symbols a
program linked with it needs. That takes a fifth to a quarter off what each
package installs: the flight package installs about 9 MB stripped and 12 MB not.
``STRIP=0`` keeps everything as cargo built it, for a build that is to be
debugged:

.. code-block:: console

   $ make packages STRIP=0

Packages
--------

``make deb`` builds them as ``.deb`` files and ``make rpm`` as RPMs, both
into ``build/packages``; ``make packages`` builds both. Each is cut from
``make stage``, which installs each package into a directory of its own
under ``build/stage``. Then, as root:

.. code-block:: console

   # apt install ./build/packages/tcspecial_0.4.0-1_amd64.deb
   # dnf install ./build/packages/tcspecial-0.4.0-1.x86_64.rpm

Each .deb also carries what Debian expects of every package, outside
``/opt/tcs`` as the files above are: ``/usr/share/doc/<package>/copyright``, in
Debian's machine-readable format, and ``changelog.Debian.gz``, both made as the
package is built, from ``LICENSE-MIT`` and the version; and lintian's overrides,
in ``/usr/share/lintian/overrides/<package>``. ``tcsmoc`` also has a
trigger that has dpkg run ``ldconfig`` once ``libtcsmoc-c.so.7`` is
installed or removed. The RPMs say the same in their own ``License``,
``%changelog``, ``%post`` and ``%postun``. ``libtcsmoc-c.so.7`` is not
executable in the .deb, as Debian wants a shared library to be, and is in the
RPM, where rpm reads what a library provides only from an executable file;
otherwise the two hold the same files under ``/opt/tcs``.

``make lint-packages`` checks the packages ``make packages`` built with
lintian and rpmlint, and the shell scripts they run or install with
shellcheck: the profile.d hooks and the links scripts as the stage has
them, the .debs' maintainer scripts and the packaging scripts. It skips, in
a line, any of the three that is not installed, and fails on any finding
that is not overridden. What is overridden is intended, and says why: for
lintian in ``packaging/deb/<package>/lintian-overrides``, which each .deb
carries, and for rpmlint in ``packaging/rpm/rpmlint.toml``, which is not
shipped.

The Rust programs alone
-----------------------

Each program's crate installs with cargo, into the prefix's ``bin``:

.. code-block:: console

   $ cargo install --path tcspecial --root /opt/tcs
   $ cargo install --path tcs-verify --root /opt/tcs
   $ cargo install --path tcs-cfge --root /opt/tcs

cargo installs programs and nothing else, so tcs-cfge installed this way has
no descriptions or schemas until ``make install-data`` puts them in
``/opt/tcs/share/tcs-cfge`` and ``/opt/tcs/share/tcspecial/schema``, and an app program installed this way is in
``bin`` rather than ``libexec``. The library crates -- ``tcsprotocol``,
``tcsmoc`` and the rest -- are taken by a Rust ground station as path or git
dependencies, and are not installed.

Crates Used
===========
These are the crates the workspace's ``Cargo.toml`` files name directly --
every manifest in it, the root and each crate under it. The
crates they depend on in turn are not listed: ``cargo tree`` shows the whole
graph, and ``Cargo.lock`` says which version of each is built.

Every one is fetched from `crates.io <https://crates.io>`_, the Rust package
registry, which is where ``cargo build`` downloads it from. Each name below
links to its page there, the version links to its documentation on
`docs.rs <https://docs.rs>`_, and the last column to the repository its source
is developed in.

*Asked* is the version the manifests ask for -- ``1.18`` admits any 1.x from
1.18 on -- and *locked* is the one ``Cargo.lock`` builds. Two figures under
*asked* are two crates asking differently, which Cargo settles on one version
that satisfies both.

``make crates-used-check``, part of ``make check``, holds the table to the
manifests and ``Cargo.lock``: it fails where a crate they name has no row, a
row names one they do not, or a row's *asked* or *locked* is out of date.

.. list-table:: The crates tcspecial is built from
   :header-rows: 1
   :widths: 18 10 14 22 26 10

   * - Crate
     - Asked
     - Locked
     - Used by
     - What for
     - Source
   * - `encoding_rs <https://crates.io/crates/encoding_rs>`__
     - 0.8
     - `0.8.44 <https://docs.rs/encoding_rs/0.8.44>`__
     - tcsprotocol
     - Decodes a configuration, simulator file or node description written in UTF-16.
     - `repository <https://github.com/hsivonen/encoding_rs>`__
   * - `env_logger <https://crates.io/crates/env_logger>`__
     - 0.10
     - `0.10.2 <https://docs.rs/env_logger/0.10.2>`__
     - tcspecial
     - Prints tcspecial's log, at the level ``RUST_LOG`` sets.
     - `repository <https://github.com/rust-cli/env_logger>`__
   * - `getrandom <https://crates.io/crates/getrandom>`__
     - 0.2
     - `0.2.17 <https://docs.rs/getrandom/0.2.17>`__
     - tcs-sim, in a web page
     - Tells rand to take its randomness from the browser, where there is no operating system to ask.
     - `repository <https://github.com/rust-random/getrandom>`__
   * - `i-slint-backend-testing <https://crates.io/crates/i-slint-backend-testing>`__
     - 1.18
     - `1.18.1 <https://docs.rs/i-slint-backend-testing/1.18.1>`__
     - tcs-cfge, tcs-moc, tcs-sim, examples/beacon (tests only)
     - Runs the windows with no display, so their tests can press buttons.
     - `repository <https://github.com/slint-ui/slint>`__
   * - `jsonschema <https://crates.io/crates/jsonschema>`__
     - 0.60
     - `0.60.2 <https://docs.rs/jsonschema/0.60.2>`__
     - tcs-cfge (tests only)
     - Checks the simulator file schema against the files it describes.
     - `repository <https://github.com/Stranger6667/jsonschema>`__
   * - `leb128 <https://crates.io/crates/leb128>`__
     - 0.2
     - `0.2.7 <https://docs.rs/leb128/0.2.7>`__
     - tcsprotocol
     - The variable-length counts the link's typed data are prefixed with.
     - `repository <https://github.com/gimli-rs/leb128>`__
   * - `libc <https://crates.io/crates/libc>`__
     - 0.2
     - `0.2.190 <https://docs.rs/libc/0.2.190>`__
     - tcsapp, tcs-cfge, tcsmoc, tcsprotocol, tcs-moc, tcspecial, tcs-sim
     - The operating system's own calls: terminals and their settings, pseudo-terminals, device controls.
     - `repository <https://github.com/rust-lang/libc>`__
   * - `log <https://crates.io/crates/log>`__
     - 0.4
     - `0.4.34 <https://docs.rs/log/0.4.34>`__
     - tcspecial
     - The logging calls tcspecial makes, which ``env_logger`` prints.
     - `repository <https://github.com/rust-lang/log>`__
   * - `miniz_oxide <https://crates.io/crates/miniz_oxide>`__
     - 0.8
     - `0.8.9 <https://docs.rs/miniz_oxide/0.8.9>`__
     - tcs-cfge
     - Packs the picture File > Print makes into its PDF, as the PDF's own Flate.
     - `repository <https://github.com/Frommi/miniz_oxide>`__
   * - `path-clean <https://crates.io/crates/path-clean>`__
     - 1.0.1
     - `1.0.1 <https://docs.rs/path-clean/1.0.1>`__
     - tcs-cfge
     - Where a name with ``..`` in it leads, for the files Save as writes.
     - `repository <https://github.com/danreeves/path-clean>`__
   * - `png <https://crates.io/crates/png>`__
     - 0.18
     - `0.18.1 <https://docs.rs/png/0.18.1>`__
     - tcs-cfge, tcs-moc, tcs-sim and examples/lander (tests only)
     - Writes the windows' screenshots, which the manuals' pictures are.
     - `repository <https://github.com/image-rs/image-png>`__
   * - `pyo3 <https://crates.io/crates/pyo3>`__
     - 0.30
     - `0.30.1 <https://docs.rs/pyo3/0.30.1>`__
     - tcsmoc-python
     - The Python extension module through which the Python ground stations use the Rust.
     - `repository <https://github.com/pyo3/pyo3>`__
   * - `quick-xml <https://crates.io/crates/quick-xml>`__
     - 0.42
     - `0.42.0 <https://docs.rs/quick-xml/0.42.0>`__
     - tcs-cfge, tcsprotocol
     - Reads configuration files written in XML.
     - `repository <https://github.com/tafia/quick-xml>`__
   * - `rand <https://crates.io/crates/rand>`__
     - 0.8
     - `0.8.8 <https://docs.rs/rand/0.8.8>`__
     - tcs-sim
     - What a simulated device sends, and the faults it is told to make.
     - `repository <https://github.com/rust-random/rand>`__
   * - `rand_distr <https://crates.io/crates/rand_distr>`__
     - 0.4
     - `0.4.3 <https://docs.rs/rand_distr/0.4.3>`__
     - tcs-sim
     - The normal distribution of a simulated sensor's noise and the physical model's wander.
     - `repository <https://github.com/rust-random/rand>`__
   * - `rfd <https://crates.io/crates/rfd>`__
     - 0.17.2
     - `0.17.2 <https://docs.rs/rfd/0.17.2>`__
     - tcs-cfge
     - The desktop's own Save dialog, for Save as, through the XDG desktop portal.
     - `repository <https://github.com/PolyMeilex/rfd>`__
   * - `serde <https://crates.io/crates/serde>`__
     - 1.0
     - `1.0.230 <https://docs.rs/serde/1.0.230>`__
     - tcs-cfge, tcsmoc, tcsprotocol, tcs-moc, tcspecial, tcs-sim
     - Turns the configuration, the commands and the telemetry into Rust types and back.
     - `repository <https://github.com/serde-rs/serde>`__
   * - `serde_json <https://crates.io/crates/serde_json>`__
     - 1, 1.0
     - `1.0.151 <https://docs.rs/serde_json/1.0.151>`__
     - tcs-cfge (tests only), tcsprotocol, tcs-verify
     - The value tree a configuration's digest is taken over and its two spellings are compared as, and the schema tests. Nothing on the link is JSON.
     - `repository <https://github.com/serde-rs/json>`__
   * - `serde_norway <https://crates.io/crates/serde_norway>`__
     - 0.9.42
     - `0.9.42 <https://docs.rs/serde_norway/0.9.42>`__
     - tcs-cfge, tcsprotocol
     - Reads configuration files written in YAML, and the editor's undo
       history, which it keeps on disk.
     - `repository <https://github.com/cafkafk/serde-yaml>`__
   * - `sha2 <https://crates.io/crates/sha2>`__
     - 0.10
     - `0.10.9 <https://docs.rs/sha2/0.10.9>`__
     - tcsprotocol
     - The SHA-256 digest of a configuration, which both ends compare, and
       the link digest; and, through tcsprotocol, of each file tcs-cfge's
       undo history is held to.
     - `repository <https://github.com/RustCrypto/hashes>`__
   * - `signal-hook <https://crates.io/crates/signal-hook>`__
     - 0.4
     - `0.4.6 <https://docs.rs/signal-hook/0.4.6>`__
     - tcsos, on Linux
     - Notes a signal in a flag, which is all a signal handler may safely do.
     - `repository <https://github.com/vorner/signal-hook>`__
   * - `similar <https://crates.io/crates/similar>`__
     - 3.2
     - `3.2.1 <https://docs.rs/similar/3.2.1>`__
     - tcs-cfge
     - The line diffs a save is merged from, so a file changes only where it was edited.
     - `repository <https://github.com/mitsuhiko/similar>`__
   * - `slint <https://crates.io/crates/slint>`__
     - 1.3, 1.18
     - `1.18.1 <https://docs.rs/slint/1.18.1>`__
     - tcs-cfge, tcs-moc, tcs-sim, tcs-ui, examples/beacon, and tcspecial
       built with ``visual``
     - The toolkit every window is drawn with.
     - `repository <https://github.com/slint-ui/slint>`__
   * - `slint-build <https://crates.io/crates/slint-build>`__
     - 1.3, 1.18
     - `1.18.1 <https://docs.rs/slint-build/1.18.1>`__
     - tcs-cfge, tcs-moc, tcs-sim, examples/beacon, and tcspecial built with
       ``visual`` (build scripts)
     - Compiles the ``.slint`` files that describe the windows.
     - `repository <https://github.com/slint-ui/slint>`__
   * - `socket2 <https://crates.io/crates/socket2>`__
     - 0.6.2
     - `0.6.5 <https://docs.rs/socket2/0.6.5>`__
     - tcspecial
     - Sets a socket up before it is bound, which the standard library cannot.
     - `repository <https://github.com/rust-lang/socket2>`__
   * - `tcscrc <https://crates.io/crates/tcscrc>`__
     - =0.1.0
     - `0.1.0 <https://docs.rs/tcscrc/0.1.0>`__
     - tcsprotocol
     - The CRCs, sums and exclusive ors that frame and check what a device sends.
     - `repository <https://github.com/vomlehn/tcscrc>`__
   * - `tcslog <https://crates.io/crates/tcslog>`__
     - 0.7
     - `0.7.0 <https://docs.rs/tcslog/0.7.0>`__
     - tcspecial
     - The vehicle's telemetry log: segment files, and recovering them after a power loss.
     - `repository <https://github.com/vomlehn/tcslog>`__
   * - `tcsxtce <https://crates.io/crates/tcsxtce>`__
     - =0.8.1
     - `0.8.1 <https://docs.rs/tcsxtce/0.8.1>`__
     - tcsprotocol, tcsmoc-python
     - tcs-xtce's runtime, the one part of tcs-xtce that is operational code: what the generated link packet code calls to pack and unpack the commands and answers, and the interface digest. Its Python, and tcs-xtce's generator, are taken from a checkout of tcs-xtce beside this tree, ``../tcs-xtce``, at the same version.
     - `repository <https://github.com/vomlehn/tcs-xtce>`__
   * - `tcsxtce-parse <https://crates.io/crates/tcsxtce-parse>`__
     - =0.8.1
     - `0.8.1 <https://docs.rs/tcsxtce-parse/0.8.1>`__
     - tcsprotocol, with ``xtce-files``, and its tests
     - Reads a device's XTCE document, where a configuration names one.
     - `repository <https://github.com/vomlehn/tcs-xtce>`__
   * - `tempfile <https://crates.io/crates/tempfile>`__
     - 3, 3.27.0
     - `3.27.0 <https://docs.rs/tempfile/3.27.0>`__
     - most crates, including examples/simple-app (tests only)
     - Scratch files and directories for tests, removed afterwards.
     - `repository <https://github.com/Stebalien/tempfile>`__
   * - `thiserror <https://crates.io/crates/thiserror>`__
     - 1.0
     - `1.0.69 <https://docs.rs/thiserror/1.0.69>`__
     - tcsmoc, tcsprotocol, tcspecial
     - Writes the error types and their messages.
     - `repository <https://github.com/dtolnay/thiserror>`__

   * - `wasm-bindgen <https://crates.io/crates/wasm-bindgen>`__
     - 0.2
     - `0.2.129 <https://docs.rs/wasm-bindgen/0.2.129>`__
     - tcsos, in a web page
     - Calls between the Rust and the page's JavaScript.
     - `repository <https://github.com/wasm-bindgen/wasm-bindgen>`__
   * - `wasm_thread <https://crates.io/crates/wasm_thread>`__
     - 0.3.3
     - `0.3.3 <https://docs.rs/wasm_thread/0.3.3>`__
     - tcsos, in a web page
     - Threads, as web workers sharing the page's memory.
     - `repository <https://github.com/chemicstry/wasm_thread>`__
   * - `web-sys <https://crates.io/crates/web-sys>`__
     - 0.3
     - `0.3.106 <https://docs.rs/web-sys/0.3.106>`__
     - tcsos, in a web page
     - The page's window, canvases and console.
     - `repository <https://github.com/wasm-bindgen/wasm-bindgen>`__
   * - `web-time <https://crates.io/crates/web-time>`__
     - 1.1.0
     - `1.1.0 <https://docs.rs/web-time/1.1.0>`__
     - tcsos, in a web page
     - The clock, where the standard library's has none.
     - `repository <https://github.com/daxpedda/web-time>`__

``tcslog``, ``tcsxtce``, ``tcsxtce-parse`` and ``tcscrc`` are TCS's own,
each a project of its own so that it can be used and tested apart from
tcspecial: ``tcslog`` is the telemetry log, ``tcsxtce`` and
``tcsxtce-parse`` are tcs-xtce's runtime and its reader of XTCE
documents, and ``tcscrc`` computes the CRCs and checksums. Each is at the
version the TCS release set, tcs-helpers' ``release-set.toml``, holds it
to.

To see where everything in the build comes from, its dependencies included::

   $ cargo tree --workspace
   $ cargo metadata --format-version 1

License
=======
TCSpecial -- the flight software, the libraries, the ground programs and the
examples -- is licensed under either of the Apache License, Version 2.0
(``LICENSE-APACHE``, or http://www.apache.org/licenses/LICENSE-2.0) or the MIT
license (``LICENSE-MIT``, or http://opensource.org/licenses/MIT), at your
option. Every crate says so as ``MIT OR Apache-2.0``.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

The crates TCSpecial is built with are under licenses of their own: see
`Crates Used`_.

See Also
========

`TCS Design and Documentation <manual.html>`__
    Every TCS manual and design document, divided by the category of
    TCS software each is about.

`The tcs-cfge manual <tcs-cfge.html>`__
    The editor of configurations and simulator configurations.

`The tcs-moc manual <tcs-moc.html>`__
    The simulated operations center.

`The tcs-sim manual <tcs-sim.html>`__
    The device simulator and its configuration.

`The tcs-verify manual <tcs-verify.html>`__
    Checking a configuration without running it.

`tcs-xtce manual <https://vomlehn.github.io/tcs-xtce/docs/tcs-xtce.html>`__
    tcs-xtce turns an XTCE description of telemetry and command packets
    into Rust, C, C++ and Python code that encodes and decodes them. The
    manual says how to generate that code and use it.

`Tcslog manual <https://vomlehn.github.io/tcslog/docs/manual.html>`__
    Tcslog is flight software that stores telemetry on board a vehicle that
    is often out of contact. The manual says how to write a log, read it
    back, and what each outcome of reading means.

`TCSpecial design <https://vomlehn.github.io/tcspecial/docs/design.html>`__
    How TCSpecial's flight software, libraries and ground programs are
    built, and why.

`Third-party integration`__
    The plan for making the tcs projects work with NASA's core Flight
    System (cFS) and JPL's F´ (F Prime). Work in progress.

.. __: https://vomlehn.github.io/tcspecial/docs/third-party.html

`Writing node types`__
    How to add a node type to TCSpecial: the modules it is written in, what
    it declares about the data its terminals carry, the lists it must be
    added to, and how to know it is finished.

.. __: https://vomlehn.github.io/tcspecial/docs/node-types.html
