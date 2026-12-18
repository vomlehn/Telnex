===============
tcs-cfge Manual
===============
.. contents:: Contents
   :depth: 2
   :local:

Introduction
============

tcs-cfge is TCSpecial's configuration editor. A configuration is a graph --
nodes, and the links that join them -- and tcs-cfge draws that graph, lets you
change it by drawing, and writes the result back to the same file tcspecial
will read aboard, in either of its spellings: YTCS, in YAML, or XTCS, in XML
(see Configuration File Formats in `the tcspecial manual
<tcspecial.html#configuration-file-formats>`__). It runs on the ground and
never flies.

It edits, in one session, everything a person draws a vehicle with: the top
configuration file, every file it includes, and, where you name one, the
simulator's own file, whose physical model tcs-cfge draws beside the
configuration. What the files mean -- node types, attributes, links, includes,
the ``tcspecial`` section -- is described in `the tcspecial manual
<tcspecial.html>`__; this manual says how tcs-cfge shows them and how to change
them. The simulator file is described in the `tcs-sim manual <tcs-sim.html>`__.

Two things about tcs-cfge are worth knowing before anything else.

**It writes as you go.** With Autosave on, which it is until you turn it off,
every edit is written to the files as it is made. There is a Save command all
the same, for the cases described under `Saving`_.

**It is lazy about what is entered and strict about what is.** A node may be
placed with nothing filled in, and an empty field is a question not yet
answered rather than a fault. A value that is filled in is held to the same
rules the flight software applies, in the same words. Requiring that
everything be entered is the business of ``tcs-verify`` and of tcspecial
itself; see the `tcs-verify manual <tcs-verify.html>`__.

Starting tcs-cfge
=================

The command line
----------------

.. code-block:: text

   tcs-cfge [-h | --help] [-r | --read-only] [--provisional-physical]
            [--print <PDF file> [--if-changed]]
            [<configuration file> [<simulator file>]]

With no file named, the window opens with no configuration in it, and
**File -> Open...** chooses one (see `Opening and closing`_). A configuration
named is opened at once. Its extension says its format: ``.xtcs``
is XTCS, in XML, and anything else, normally ``.ytcs``, is YTCS, in YAML. The file need not
exist yet: a name that is not there is how a new configuration is begun, and
any directories missing from its path are made when it is first written.

The second file, if given, is the simulator's configuration. It is always
YAML, and its name must end in ``.yaml``; any other name, ``.yml`` included,
is refused before the window opens. Like the configuration, it need not exist
yet.

``-r``, ``--read-only`` and ``--readonly`` are three spellings of one flag,
and it may go anywhere on the line: see `Read-only sessions`_. Any other word
starting with a dash is refused, so that a mistyped flag is not taken for the
name of a configuration to create. More than two files are refused too.

``--provisional-physical`` allows the simulator file's world the
experimental and provisional parts of the physical model, which are
otherwise reported as problems: see "Experimental and provisional" in the
tcs-sim manual.

``--print <PDF file>`` opens no window: it prints the configuration named --
every page of it, as **File -> Print...** does -- to the PDF, and writes
nothing else. The configuration must be there, and the PDF's name must end in
``.pdf``, so that a name forgotten is not taken for the configuration's. The
panes are divided as they are until somebody moves them, whatever your
settings say, so that the print is the same whoever makes it.

The PDF records a digest of the files it was printed from: the configuration
in both its spellings, each file it includes, and the simulator file. With
``--if-changed``, a PDF whose digest is still the files' is left as it is, and
tcs-cfge says it is up to date. ``make example-pdfs`` prints every example's
configuration this way, so only the examples whose files have changed are
printed again, and a test fails while any example's PDF is out of date.

``-h`` or ``--help`` prints the usage, with a line apiece on the files and the
flags, and exits. Given a command line it does not take, tcs-cfge prints its
usage on the error output and exits with status 2.

What happens as it starts
-------------------------

Before any window opens, tcs-cfge reads its preferences (see `Where tcs-cfge
keeps things`_) and deletes the undo histories of sessions nobody is coming
back to -- any more than a week old, and any whose configuration is no longer
there -- saying on the error output how many it removed.

It then reads the files. **A file that is there and cannot be read ends
tcs-cfge**, with a message on the error output naming the file and saying why,
and exit status 1. That covers a file that does not parse, one that cannot be
opened, and a simulator file that parses but cannot be joined to the
configuration -- two entries of one name, or an entry naming a device the
configuration does not have. tcs-cfge writes every edit as it is made, so a
session opened on a file it had not read would replace that file at the first
edit; such a file is put right in a text editor instead.

A configuration that does not exist yet opens with a ground station already
in it -- a ``gateway_radio`` node called ``gateway-1``, in the upper right of
the Gateway pane -- and with the ``tcspecial`` section's fields present and
empty, except the beacon interval, which starts at 1000 ms. All of that is
one edit, so one Undo takes it back.

Then the undo history of an earlier session is recovered if there is one:
see `Crash recovery`_.

From a checkout
---------------

The top-level Makefile runs tcs-cfge out of the source tree:

.. code-block:: console

   $ make runguiy TCS_CFGE_FILE=tests/manual/thermostat
   $ make runguix TCS_CFGE_FILE=tests/manual/thermostat
   $ make runsimguiy TCS_CFGE_FILE=tests/manual/thermostat

``runguiy`` opens the YAML spelling of ``TCS_CFGE_FILE`` and ``runguix`` the
XML; whatever extension the variable carries is replaced. ``runsimguiy`` and
``runsimguix`` open the simulator file beside it as well, named by
``TCS_CFGE_SIM``, which defaults to the configuration's stem with ``sim`` on
the end. ``TCS_CFGE_FILE`` defaults to ``example.ytcs``, the shipped example,
which tcs-cfge will rewrite as it is edited; ``git checkout example.ytcs`` puts
it back. ``make verify`` checks the file the same variable names.

The window
==========

The main window's title says what it is editing, ``TCSpecial
Configuration:`` and the configuration's path, shortened the way file
managers shorten one: your home directory as ``~``, and, when it is too
long for the title bar, the directories between the first and the last few
left out, as ``…``, so that it always ends with the file's name. A
read-only session says ``(read-only)`` in the title.

Under the menu bar is a bar of buttons and messages, and under that, side by
side, the selection column on the left and the sheet on the right.

.. figure:: shots/tcs-cfge-window.png
   :width: 100%
   :target: shots/tcs-cfge-window.png
   :alt: The main window on the battery example, with eight numbered
         markers. Along the top the menus File, Edit and View (1). Under
         them the bar: the Undo and Redo arrows, greyed, the Save button,
         Arrange, 0 edits can be undone and saved (2). Down the
         left the selection column, its lists headed Physical node types,
         Sensor/actuator types, Vehicle node types and Gateway node types (3).
         The rest is the sheet, divided into the Physical pane, with the
         simulator's components such as battery and sun as hexagons (4);
         the Sensors/actuators pane, with shunt, monitor and science as
         parallelograms (5); the Vehicle pane, with battery_amps, bus_volts,
         charge and shedding as rounded rectangles (6); and the Gateway
         pane, with the gateway node as a plain rectangle (7). A divider
         between two panes has a handle halfway down (8). Lines join the
         nodes.

   The battery example as it opens, with its simulator file: (1) the
   menus, (2) the bar, (3) the selection column, (4) to (7) the Physical,
   Sensors/actuators, Vehicle and Gateway panes, (8) a divider's handle.

The sheet and its panes
-----------------------

The sheet is divided into working panes, each with its name in light grey
italic at its top: ``Sensors/actuators``, ``Vehicle`` and ``Gateway``, left to
right. What the vehicle carries -- sensors, actuators, driven lines, programs
it runs as devices -- goes in the Sensors/actuators pane; the vehicle's own
graph -- computations, logs, tees, apps and subdiagram boxes -- in the Vehicle
pane; the link to the ground in the Gateway pane. A node stays in its own pane:
a drag that would carry it across a divider stops at the divider. A
configuration read from a file that draws a node in the wrong pane, or off
the grid, or on top of another, is shown with the node moved into place;
that is not an edit, and nothing is written until the node is moved by hand.

Left of the Sensors/actuators pane is a fourth, labelled ``Physical``, which holds the
simulator file's physical model: see `The simulator file`_. It is drawn
whether or not a simulator file was given.

Each pane is painted its own pale tint, but the pane is never told by its
tint alone: each carries its name, and each kind of node has an outline of
its own (see `How a configuration is drawn`_).

The dividers between the panes each carry a handle halfway down; drag it to
move the divider. A pane cannot be made narrower than a tenth of the working
width, and a divider stops against a node rather than passing over it. Where
the dividers are is a preference of yours, not part of the configuration, and
is kept in the preferences file.

The selection column
--------------------

Down the left of the window are the selection lists, one per pane and in the
same order: the physical list at the top, then the devices, the vehicle's
nodes and the gateway's. Each list shows its types drawn as they will be
drawn on the sheet, under headings, in alphabetical order within each
heading. The lines between the lists can be dragged to share the column
differently, no list going below a tenth of it; where they are is kept in the
preferences file too.

The types offered come from the description tree (see `Where tcs-cfge keeps
things`_). A type the tree describes is offered as its descriptions -- the one
``compute`` type is offered as ``thermostat``, ``to_kelvin``, ``to_value``,
``vote`` and ``process``, each with its function already set -- and a type it
says nothing about is offered as itself. Without a tree at all, every type is
offered as itself.

The bar
-------

Left to right:

* where the window shows a subdiagram's page, that subdiagram's name;
* **Undo** and **Redo**, an arrow apiece with the name of the edit each would
  take back or put again, greyed when there is none;
* **Save**, drawn as a floppy disk;
* **Arrange**, which lays every node out afresh (see `Arranging`_). While
  any node of the page lies outside its own pane across, it is emphasised and
  says so in words: ``Arrange: 2 nodes are outside their panes``;
* **N errors**, present only while there are errors (see `Checking`_);
* **N concerns** and **N set aside**, each present only while it counts
  something;
* how many edits can be undone;
* the state of the files: ``saved``; ``not saved``, with Autosave off and
  edits the files do not have yet; what the last command did; or, in orange
  and bold, what stopped the last write.

The menus
---------

**File**
    **New...** (Ctrl+N), **Open...** (Ctrl+O), **Open recent**, and **Close**
    (Ctrl+W), **Save** (Ctrl+S), **Save as...** (Ctrl+Shift+S),
    **Autosave** (a check box), **Edit sensor/actuator groups**, **Edit simulated
    sensor/actuator groups** (greyed when no simulator file was given), **Print...**,
    and **Exit** (Ctrl+Q). See `Opening and closing`_.

**Edit**
    **Undo** (Ctrl+Z) and **Redo** (Ctrl+Shift+Z), as the buttons above the
    drawing do, each saying what it would undo or redo; **Cut** (Ctrl+X),
    **Copy** (Ctrl+C), **Paste** (Ctrl+V) and **Select all** (Ctrl+A), on the
    nodes selected on the page (see `Copying, cutting and pasting`_);
    **Delete**, which takes what is selected as the Delete key does: a line
    at once, a node after asking, a physical component; **Find...** (Ctrl+F)
    and **Find next** (F3), see `Finding a node`_; then **Edit tcspecial
    parameters** and **Arrange the nodes**.

**View**
    **Zoom to the drawing** fits every node and physical component in the
    view; **Zoom to the selection** fits the node, line or component selected,
    and is greyed while nothing is; **Actual size** draws the sheet at its own
    size; **Fit the width**, which is how a window starts, draws the sheet as
    wide as the window allows. A window narrower than the sheet draws the
    sheet smaller rather than cutting panes off. **Zoom in** (Ctrl+=) and
    **Zoom out** (Ctrl+-) draw it a quarter larger or smaller, keeping the
    middle of the view where it is, between a quarter of its size and twice
    it. Only the drawing is scaled: positions written to the file are in the
    sheet's own pixels whatever the zoom.

**Help**
    **tcs-cfge manual** opens this manual in the desktop's browser: the copy
    in the checkout tcs-cfge was built in, where there is one, which is the
    manual of that build and needs no network, and otherwise the published
    one. **About tcs-cfge** says which release it is, and its license.

While a question tcs-cfge asked at startup is waiting for an answer, the main
window is greyed and takes no presses, and the menus are disabled.

How a configuration is drawn
============================

Every node is drawn the same size, its name in the middle and its type along
the inside of its top -- for a compute node, its function instead, such as
``vote`` or ``to_kelvin``. Which pane a node belongs in is said by its
outline: a device is a parallelogram, a node of the vehicle's own graph a
rectangle with rounded corners, and a gateway a plain rectangle. Within one
outline the types are told apart by the line around them -- single, doubled,
dashed, dotted -- its weight, and how the name is set. Every type also has a
colour of its own, but no two types differ by colour alone.

A node's **terminals** are small boxes in its corners, each with an arrow
showing which way its data goes. Along the top, the device's own data on its
way to the ground: it arrives at ``world-in`` on the left and leaves by
``world-out`` on the right, the arrows pointing right. Along the bottom, what
the ground sends on its way to a device: it arrives at ``moc-in`` on the
right and leaves by ``moc-out`` on the left, the arrows pointing left. A node
shows only the terminals its type has, so a device has two, on its right,
and a gateway two, on its left.

A **line** is a link. It runs from a terminal to a terminal along a route
that turns square corners and goes around nodes, with an arrowhead at the
end it arrives at. The two streams' lines are drawn in different colours,
and are also told apart by the row of terminals they leave and reach: the
top row for the device's own data, the bottom row for what the ground sends.
A line's names are not written beside it: rest the pointer on it and a tip
shows the node it leaves, the node it reaches and the input there where it
names one, and under them any comment the file has for the link.

A **subdiagram's box** is a little taller than a node, says under its name
how many nodes it holds and how many lines cross its edge, and has a mark in
the middle of its bottom edge that opens it.

A **physical component** is a hexagon pointed at both ends with a dotted
edge, narrower than any node, with its type along its top and its name in
the middle. It has at most two terminals, both on its right: an output at the
top and an input below it. The lines of the physical model are dashed, where a
configuration's links are solid.

**Orange means something is wrong**, and nothing else on the sheet is
orange. A node with something wrong with it has its body drawn orange, its
outline left as it was and its name and terminals drawn in black, and it is
also counted and named in words on the bar's errors button. A node whose type
this build does not know is drawn as a small open square, which no real type
is. A terminal nothing is linked to, and not marked optional, is drawn yellow
with a dotted outline (see `Concerns`_). Red is not used: it is kept for what
is safety-critical.

A selected node, component or line is outlined in dark grey; a selected line
is drawn over a wider line.

Nodes
=====

Placing a node
--------------

Click a type in its list and a node of that type is placed in its own pane,
as high up as it fits in view without covering anything, and the sheet
scrolls to it. Or press on the type and drag: the shape comes out of the list
under the pointer, and letting go over the sheet places the node there, on
the grid and in its own pane -- let go in another pane, it stops at its own
pane's edge. Let go anywhere off the sheet, it places nothing. Either way it
is one edit.

A new node is named after what was placed, a hyphen and the first number no
node has: ``i2c-1``, then ``i2c-2``, and ``i2c-1`` again if the first is
deleted. The number says the name is tcs-cfge's suggestion; rename it.

Selecting, moving and the node's menu
-------------------------------------

A press on a node selects it, and a press that moves more than a few pixels
drags it, its lines following. A node moves in steps of five millimetres on the sheet, which keeps
terminals level with each other, and stays in its own pane. Because the
corners hold the terminals, a press on a corner takes a line rather than
moving the node.

A right click selects a node and opens its menu: **Edit**, which opens the
node's window, and **Delete**. A subdiagram's box has **Open** first. A click
anywhere else on the sheet selects nothing and closes any menu.

To select several nodes, hold Ctrl or Shift and press each one; the same
press on a selected node takes it out again. Or drag on bare sheet: a box
follows the pointer, and every node wholly inside it is selected when you let
go, beside what was already selected if Ctrl or Shift is held. **Edit ->
Select all** selects every node on the page. Dragging any of the selected
nodes moves them all, the others and the lines to every one of them following
the pointer; each stays in its own pane when you let go, and one Undo puts
them all back. A click on one
of them without dragging selects it alone.

The Delete key, or Backspace, removes what is selected: a line at once, a
node after asking. The question names the node and the lines that go with it;
with several nodes selected, it names them all, and the Delete in any of their
menus asks about them all too. Every line to or from a deleted node goes too,
and one Undo puts all of it back, each node where it was. Cancel leaves
everything, the history included, as it was.

Copying, cutting and pasting
----------------------------

**Edit -> Copy** (Ctrl+C) takes a copy of the nodes selected on the page and
of the lines between two of them. **Edit -> Cut** (Ctrl+X) does the same and
removes the nodes, with every line that touches them, in one edit. **Edit ->
Paste** (Ctrl+V) puts what was taken on the page whose window it is chosen in,
selected, in one edit, so one Undo takes the whole paste back.

* A line with only one end among the copied nodes is not pasted.
* A pasted node keeps its name if no node in any file of the configuration
  has it, which is how a Cut and a Paste move nodes to another page.
  Otherwise it is numbered as a new node is: ``sensor`` and ``sensor-1``
  both paste as ``sensor-2`` when those two are taken.
* A pasted node keeps its place, moved down the sheet a step at a time until
  none of what is pasted lands exactly on a node already there, so a copy
  pasted beside its original is seen beside it.
* A subdiagram's box cannot be copied: open it and select its nodes instead.
  What the simulator's file says about a device, the ground's command
  bindings and a page's exports are not copied with a node.

What was copied stays until something else is copied, through **File ->
Open**, so nodes can be copied out of one configuration and pasted into
another. It is kept by tcs-cfge, not by the desktop: it cannot be pasted into
another program, nor anything from another program into tcs-cfge.

A node's window
---------------

A node's window shows its name, as a field with a small ``x`` beside it that
clears it, the attributes its type declares, its comment, and what is wrong
with it, if anything. Where a simulator file was given and the node is a
device, the simulator's settings for it follow under a heading of their own,
in two columns below the node's own fields, their labels in italic, because
they are written to the other file. A field
the configuration requires is marked beside its name; while a field has the
focus, what the description tree says about it is shown at the foot of the
window, and the same is shown beside its name while the pointer rests on
the name. Below the node's own fields is a tick box for each of its
terminals, ``world-in-optional`` and so on, ticked where the terminal is
meant to be left with nothing linked to it (see `Concerns`_). Several windows may be open at once, so two nodes can be compared side
by side, and each stays open until its **Close** button is pressed.

A device's window has a **Datasheet** button under its type. Press it, and
the datasheet of the node's part opens in your web browser: tcs-cfge hands
the address to ``xdg-open`` and does not wait for it. Where TCS knows no
address for the part -- an ``unk-`` part of your own, or one whose maker's
copy has gone -- the window says "No datasheet found" instead, and gives a
**Datasheet address** field under it. To give the part a datasheet:

#. Type its whole address in **Datasheet address**, starting ``https://``.

#. Press Enter, or move to another field. The **Datasheet** button appears,
   and the address is written at the part's entry in the configuration, in
   both its spellings: once for the part, however many nodes are under it.
   **Undo** takes it back.

An address that is not one -- not starting ``https://``, or with a space in
it -- is refused, and the window says why under the field, which keeps what
you typed so you can put it right. To take a datasheet away, empty the field
and press Enter. A part whose datasheet TCS knows has no field: its address
is TCS's to give. If nothing opens when you press **Datasheet**, look in the
terminal tcs-cfge was started from: an opener that cannot be started is
reported there.

.. figure:: shots/tcs-cfge-device.png
   :target: shots/tcs-cfge-device.png
   :alt: temp_1's window, opened without a simulator file: the name temp_1
         in a field with an x beside it; under it Sensor (i2c_tmass) and a
         Datasheet button; the line Part: Texas Instruments TMP117,
         high-accuracy temperature sensor (sensor), with a Find a part
         button beside it; then the fields path, marked with an asterisk and
         holding /dev/i2c-1, address, marked and holding 0x48, group holding
         zone_temps, read_size holding 2, sim_address holding
         127.0.0.4:5201, world-out-type holding i16, two tick boxes, ten_bit
         and pec, unticked, and the rest empty; then two more tick boxes,
         moc-in-optional, ticked, and world-out-optional, unticked; a comment
         box; under About,
         A temperature sensor on an I2C bus, fixed to a thermal mass; and a
         Close button.

   A device's window with no simulator file: its own fields only. Here
   ``temp_1``, of the thermostat example, a TI TMP117.

.. figure:: shots/tcs-cfge-field-tip.png
   :target: shots/tcs-cfge-field-tip.png
   :alt: Part of the same window: the fields polling_interval to timeout,
         and under the name read_size a pale yellow box saying How many
         bytes a reading is, at most.

   The pointer resting on a field's name: what the description tree says
   of it, here ``read_size``'s.

.. figure:: shots/tcs-cfge-device-sim.png
   :target: shots/tcs-cfge-device-sim.png
   :alt: The same window with the example's simulator file: the same name,
         type, Datasheet button, part line and fields, and below them, under the
         heading simulated sensor, the simulator's settings in two
         columns, their names in italic: group holding zone_temps, noise
         0.03 K, accuracy 0.1 K, lag 4 s, and the rest, simulate, protocol,
         packet_interval, drop_percent, drift and others, empty; then the
         comment, About and Close.

   The same window with the simulator file open too: the simulator's
   settings for the device follow in two columns, in italic, because they
   are written to the other file.

A rectangular wave's window (see "rectangular_wave" in the tcspecial
manual) states its pulse duration or its duty factor, and shows the other,
worked out from it, greyed in its empty box: type in that box and the node
states that one instead, and then has to stop stating the other, since a
wave stating both is refused. Below the fields is the wave drawn: two
cycles of it, from where its rising edge crosses halfway between the two
states, with the high state level with ``1`` and the low with ``0``, and a
dotted line where the wave is when tcspecial opens the node, which is its
``phase``. What the electronics it drives did before that is not known to
the editor, and is not drawn. Nothing is drawn while the wave's settings
cannot be read, as when a field is empty or wrong.

.. figure:: shots/tcs-cfge-wave.png
   :target: shots/tcs-cfge-wave.png
   :alt: The window of the wave example's node pattern: function
         rectangular_wave, type-out u16, high_state 4000, low_state 100,
         period 2 s, pulse_duration showing 500 ms in grey, duty_factor
         25 %, rise_time and fall_time 100 ms, phase 90 deg and
         polling_interval 50 ms. Below them the caption two cycles, from where
         the rising edge crosses halfway; dotted, where it starts, and a
         picture with 1 and 0 at its left: a line that is high for a short
         part of each of two cycles, its edges sloping, and a dotted
         vertical line where the first falling edge crosses halfway.

   The wave example's ``pattern``: a duty factor of 25 % stated, and the
   pulse duration it comes to, 500 ms, shown greyed.

Choosing a device's part
~~~~~~~~~~~~~~~~~~~~~~~~

Under the Datasheet button, a device's window says which part the node is:
its maker, the part, what the part is and whether it is a sensor, an
actuator or both. A node just placed is a part TCS does not know,
``unknown`` and an ``unk-`` number, until you choose one. To choose one:

#. Press **Find a part**. Four fields open under the part line, with a
   **Search** button.

#. Say as much about the part as you know, and leave the rest empty:

   **Is a**
      Sensor, actuator or sensor/actuator, as the part's datasheet says,
      or any of them.
   **Kind**
      Words from what the part is: ``temperature``, ``pressure``,
      ``current``, ``load switch``.
   **Maker**
      The maker's short name, as a configuration writes it, or its own
      name: ``ti``, ``Texas``.
   **Part**
      The part number, as a configuration writes it or as its maker does:
      ``tmp117``, ``INA2``.

   Part of a word is enough, and case does not matter: ``ina2`` finds the
   INA219, the INA226, the INA228 and the INA260.

#. Press **Search**, or Enter in a field. The parts that match are listed
   under it, one to a row, as their makers write them. Only parts a node
   of this type can be are listed: an ``i2c`` node is offered I\ :sup:`2`\ C
   parts, never a SPI-only one. If nothing matches, the window says so;
   ask less and search again. With every field empty, every part the node
   could be is listed.

#. Press **Use** beside the part. The part line changes, and the node is
   written under that maker and part in the configuration, in both its
   spellings, and in the simulator file if one is open. **Undo** takes it
   back in one step.

What you typed stays in the fields while the node's window is open, so a
second search starts from the first; open the window again and they are
empty. **Close the finder** hides the fields without emptying them.

.. figure:: shots/tcs-cfge-part-finder.png
   :target: shots/tcs-cfge-part-finder.png
   :alt: The battery example's monitor window with the finder open. Under
         the part line, Texas Instruments INA226, current and power monitor
         (sensor), and a Close the finder button, are the fields Is a,
         showing sensor, actuator or both; Kind, holding current; Maker
         and Part, empty, showing what may be typed there; and a Search
         button. Under them four rows, each with a Use button: Analog
         Devices LTC2991, octal voltage, current and temperature monitor;
         Texas Instruments INA219, INA226 and INA260, current and power
         monitors. Then Not a part TCS knows, with two buttons, A new
         unknown part and Use Maker and Part as typed. The node's own
         fields follow.

   The finder, having searched for parts that measure current: four that
   an ``i2c`` node can be.

A search finds only parts TCS knows. Under the results, **Not a part TCS
knows** offers two buttons for a part it does not:

**A new unknown part**
   Puts the node under ``unknown`` and the next ``unk-`` number, after the
   highest any node of the configuration has. Use it for a part you have
   not chosen yet, or one no maker's number fits.
**Use Maker and Part as typed**
   Puts the node under the maker and part number in the **Maker** and
   **Part** fields, exactly as you typed them, with ``unknown`` for a maker
   left empty. Use it for a real part TCS does not have, such as
   ``acme`` and ``x-100``. Names are written in lower case, with no spaces;
   one in capitals, a part TCS knows under another maker -- ``acme`` and
   ``ina226`` -- or no part number at all is refused, and the window says
   why under the buttons.

Either is one edit, which **Undo** takes back. ``tcs-verify --summary``
lists every part TCS does not know, so that what flies unchecked is in one
place.

A value is taken when you are done with it -- on Enter, on leaving the field,
on Close, or when the window is closed -- not at each keystroke. A tick box
is taken at once. A cleared field leaves the attribute out of the file, which
is what an empty value means to the checking anyway.

A value with a space before or after it, such as ``" 5"``, is not taken: the
window says so in orange, under the fields, and the field keeps what you
typed. Take the space out and press Enter, and the message goes. The file
would refuse that value too, so the editor never writes one.

Going on from the example under `Drawing a line`_:

#. .. figure:: shots/tcs-cfge-edit-1.png
      :alt: log-1, marked 1, outlined in dark grey as selected, and beside
            it a menu offering Edit and Delete.

      Right-click ``log-1`` (1). It is selected and its menu opens.

#. .. figure:: shots/tcs-cfge-edit-2.png
      :alt: log-1's window: the name log-1 in a field with an x beside it,
            the type log under it, the fields directory, marked with an
            asterisk and holding /tmp/telemetry, and format, marked and
            empty; a comment box; under About, Records what reaches it
            rather than passing it on; and a Close button.

      Choose **Edit**, and the node's window opens. ``directory`` and
      ``format`` are marked ``*``, the configuration requiring them. A
      directory has been typed and taken; ``format`` waits for an answer.

Renaming
--------

A node is renamed in its window's name field. The new name is refused, with
the reason under the field, if any other node in any file of the
configuration has it, if a physical component has it, if it is empty, or if it
has a dot or a slash in it, which a line reads as separators. A rename is one
edit and takes everything that names the node with it: its lines, its
simulator settings, the command bindings that name it and its showing at its
page's edge. A subdiagram's box is renamed the same way, which renames the
subdiagram; its file stays where its ``path`` says.

Arranging
---------

**Arrange**, on the bar or as **Edit -> Arrange the nodes**, lays out every
node of the page afresh, the way its data flows: devices in a column down
their pane, the vehicle's nodes in columns by how many steps from a device
each is, the ground in a column of its own, each node level with what feeds
it where there is room. It is one edit, so one Undo puts a hand-made layout
back, and nothing is recorded when there was nothing to move.

Lines
=====

Drawing a line
--------------

A line is drawn in three clicks:

1. Click a terminal. The line is now in hand: a dashed line follows the
   pointer, and a box along the bottom of the sheet says what to click next.
2. Click the node the line is to reach, anywhere on it. A menu headed with the
   node's name offers what the line can become there -- the terminal of the
   same stream at that end, or each of a node's named inputs, ``in0``,
   ``in1`` and so on.
3. Choose one.

A line may be drawn from either end, from the data source or from the sink
that wants feeding; the file says the same thing either way. Escape, a right
click, Cancel in the menu or a click on bare sheet puts the line down and
changes nothing.

What cannot be made is in the menu too, greyed and saying why in words:
``world-in (fed by to_k1)`` for an input something else already feeds,
``world-in (joined already)`` for a line the configuration has. A node with
nothing at all for the line offers no menu, and the line stays in hand while
the box on the sheet says so. tcs-cfge will not draw a line from a node to
itself, one that carries one stream into the other, one the configuration
already has, or a second line into an input that does not merge.

For example, to record the battery example's bus voltage in a log of its own:

#. .. figure:: shots/tcs-cfge-place-1.png
      :width: 100%
      :alt: The vehicle list scrolled down to the heading Ends of the
            graph, its log entry marked 1. On the sheet a new node, log-1,
            in the upper right of the Vehicle pane. The bar's Undo button
            reads add log "log-1", the concerns button 2 concerns, and
            the bar says 1 edit can be undone.

      Click ``log`` in the vehicle list, under *Ends of the graph* (1). A
      node called ``log-1`` is placed as high in the Vehicle pane as it fits.
      Nothing is joined to it and nothing is filled in yet, which
      ``tcs-verify`` warns of. That is how every node starts, not an error,
      so the bar's concerns button counts it (see `Concerns`_).

#. .. figure:: shots/tcs-cfge-place-2.png
      :width: 100%
      :alt: log-1's upper left terminal marked 2, a short dashed line
            running from it towards bus_volts, and along the bottom of the
            sheet a box saying: A line from world-in is in hand: click a
            node to join it. Escape, or a click on bare sheet, puts it down.

      Click ``log-1``'s ``world-in`` terminal, in its upper left corner (2).
      The line is in hand: a dashed line follows the pointer, and the box at
      the foot of the sheet says what to do next.

#. .. figure:: shots/tcs-cfge-place-3.png
      :width: 100%
      :alt: bus_volts marked 3, and over it a menu headed bus_volts
            offering New line from world-out, and Cancel.

      Click ``bus_volts``, anywhere on it (3). Its menu offers what the line
      can be there: a new line from its ``world-out``.

#. .. figure:: shots/tcs-cfge-place-4.png
      :width: 100%
      :alt: A line now runs from bus_volts's upper right terminal to
            log-1's upper left, log-1 marked 4. The bar's Undo button reads
            link "bus_volts" to "log-1", the concerns button 1 concern,
            and the bar says 2 edits can be undone.

      Choose it. The line is drawn (4) and written, and Undo names it. One
      concern about the log is gone; another is left, since nothing of the
      log is filled in yet, which is done in its window, next.

Moving and removing a line
--------------------------

Click the terminal at one end of an existing line and that end comes off into
the hand. The next node clicked offers to move it to that node's terminal of
the same name, the far end staying put, as one edit; the menu also offers a
new line from the terminal instead. Clicked back on the node it came from,
the menu offers to take the line out, and so does the Delete key while it is
in hand. A terminal with several lines on it starts a new line, since nothing
says which of them was meant.

A line can also be selected by clicking it, and removed with Delete or
Backspace; a right click on it opens a menu whose one item is **Delete**.

Subdiagrams
===========

A configuration's included files are its subdiagrams, and they nest: a
subdiagram may include subdiagrams of its own. On the page of the file that
includes it each is a box, drawn in the Vehicle pane under the subdiagram's
name, whose four corner terminals are its edge: what of it the files around it
may join, as its ``exports`` section says (see `the tcspecial manual
<tcspecial.html>`__). A node inside a box, however deep, is drawn at the box,
and the box counts everything inside it. The ``subdiagram`` entry, under
**Pages** in the vehicle list, places a new one on the page you are on, which
tcs-cfge writes to a file of its own beside that page's file, in the top
file's format, and names in that file's ``include`` list.

**Open** in the box's menu, or the mark in the middle of its bottom edge,
opens its page in a window like the main one, with the same panes, lists,
bar, menus and edits. Opening one that is already open brings its window
forward. Every window shows the one document, so they never disagree, and
each is redrawn after every edit.

On a subdiagram's page, a margin either side labelled *outside* holds the
four edge terminals again: ``world-in`` and ``moc-out`` on the left,
``world-out`` and ``moc-in`` on the right. A line from another file runs to
the edge, and a node the file exports that nothing outside joins yet is drawn
joined to the edge by a line labelled *not joined outside*.

Lines are drawn across the edge with the same three clicks:

* on any page, clicking a box with a line in hand offers a line to each
  node its file exports at that terminal, a node of a subdiagram inside it
  among them where its file passes one on, and a line taken from a box's
  terminal offers one from each exported node. A box that exports nothing
  there offers no menu, and the window says to open it and join a node to
  its edge;
* inside, clicking an edge terminal and then a node, or a node's terminal
  and then the edge terminal of the same name, offers to show that node
  outside there or to hide it again, and a new line to each node outside that
  can take it. Hiding is greyed, saying why, while a line from another file
  joins the node there. Showing, hiding and the line made with a showing are
  each one edit, and are written into the file's ``exports``. A line to a
  node outside, from deep inside nested subdiagrams, shows the node at every
  edge it leaves by, in that one edit; and a node inside other subdiagrams is
  offered only where each of them shows it.

tcs-cfge writes each node, group and command binding back to the file it was
read from.

The simulator file
==================

Given a simulator file, tcs-cfge edits it in the same session: one Save writes
both files, and one Undo takes back whichever the last edit touched. Without
one, the physical list is greyed and the Physical pane says to open a simulator
file.

**A device's simulator settings** are in its own node window, under their
heading. A file tcs-cfge begins names each device of the configuration under
its type and nothing else; a setting is written only when it holds a value.

**Simulator groups** are edited from **File -> Edit simulated
sensor/actuator groups**, which can also make a group with **New** and remove
one with **Remove**.

**Physical components** are placed from the physical list, under ``Thermal``,
``Power`` and ``Motion``, as nodes are from theirs: click a type and it is
put down the Physical pane, or drag it there. A new component is named after
its type, an underscore and a free number -- ``heater_3`` -- and its window
opens at once, showing its type's settings and what the simulator's own
reader says is wrong with them, such as a figure without its unit. A
component the reader would refuse is drawn orange.

A component is handled as a node is: dragged to move it, right-clicked for
**Edit** and **Delete**, renamed in its window. A line from its output or
input terminal to another component makes a physical connection; to a
device, or a subdiagram's box, it sets that device's ``connects``. A line
from a device's terminal to a component does the same: from a ``moc``
terminal it offers the component's inputs, from a ``world`` terminal its
outputs. Where a line could mean more than one terminal tcs-cfge asks, offering
each, with Cancel; a join already made is offered greyed, saying so.
Deleting a component removes its connections and takes it out of every
device's ``connects``, and one Undo puts all of it back. The world's
``ambient_temp``, and taking away a connection or a join, are done in the
simulator file by hand for now.

Each component is drawn on the page it was placed from. Where each was drawn
is kept in a ``tcs-cfge`` section at the end of the simulator file, which
tcs-sim ignores; see the `tcs-sim manual <tcs-sim.html>`__.

Groups and tcspecial parameters
===============================

**File -> Edit sensor/actuator groups** opens a window for the configuration's
device groups: choose a group, or make one with **New**, and set its name,
its interval, and which devices are in it. Below those are the attributes
every device of the group declares; a value typed there is written to every
device in the group as one edit, and a field whose devices disagree says
so. ``group`` and ``polling_interval`` are never written to the members. Renaming a
group renames it on every node in it. **Remove this group** removes it.

**Edit -> Edit tcspecial parameters** opens the configuration's ``tcspecial``
section: where commands are taken, where beacons go, where the log is
written. Every attribute the section may have is offered, those that must be
stated first and marked. A parameter cleared is left out of the file. Rest
the pointer on a parameter's name and what it is is shown beside it, as it
is in a node's window; so it is for a simulator's setting, in a device's
window, a group's or a physical component's. Those words are the schemas'
(see `Schemas beside the tree
<tcs-cfge-design.html#schemas-beside-the-tree>`__), the same an editor
shows for a file written by hand.

Checking
========

tcs-cfge asks ``tcs-verify`` about the files as it starts and after every edit,
so what it says about a configuration is what ``tcs-verify``, tcspecial,
tcs-moc and tcs-sim say, in their words. There are three kinds of answer.

Errors
------

An **error** is something the vehicle would refuse: a value a rule refuses,
two nodes of one name, two lines into one input, a line to a node that is not
there. While there are any, the bar has a button saying how many --
``3 errors`` -- whose menu lists them one a line. The menu lists every
error ``tcs-verify`` finds in the files, in its words, beside tcs-cfge's own:
one about a node names the node, and any other starts with the name of the
file and the line it is about, as ``battery-sim.yaml:97:``. What
``tcs-verify`` only warns of -- a node joined to nothing, or with fields it
requires left empty, which is every node just placed -- is not an error and
is not listed here, but counted with the concerns (see `Concerns`_). A node
tcs-cfge finds wrong is drawn orange, and is always in the menu. Choosing one
goes to it:

* a node's error shows the node in the middle of its page, selected, with its
  window open;
* a line's error shows the line in the middle of its page, lit by a wide pale
  line under it, so it stands out by its width;
* a name two nodes share, or a node with no name, is first given a name
  nothing has -- the one repair tcs-cfge makes by itself -- and then shown as a
  node's error is;
* a group's error opens the groups window on that group, and an error in the
  ``tcspecial`` section opens the parameters window.

The errors are worked out again after every edit and as a node's window
closes, so one put right leaves the menu, and the button goes with the last.

If the configuration has errors when it is opened, a question in front of the
main window says so -- whether some nodes have values that are not valid,
some links are not, or there are other errors -- with **Ignore**, which
leaves the errors standing and lets you work, and **Quit**. Ignoring is for
this session only and is not written anywhere. Either way every node is on
the sheet in its pane, so a configuration can be looked at before it is put
right.

.. figure:: shots/tcs-cfge-open-errors.png
   :width: 100%
   :alt: The main window greyed, and in front of it a box headed This
         configuration has errors the vehicle would not fly with, saying
         Some nodes have attribute values that are not valid. There are
         other errors as well. Each is drawn in orange. Choose one from the
         errors button on the bar to go to it. Buttons Copy, Quit and
         Ignore.

   The battery example opened with the shunt's port changed to 99999 in
   the file.

An error made while you work is also said once in a small window, headed
*Something is wrong with the configuration.*, that has to be acknowledged; it
is said again only if it goes away and comes back. Its **Copy** button puts
what it says on the clipboard.

Here, in the battery example, an address whose port cannot be one is typed
into the ``shunt``'s ``address`` field:

#. .. figure:: shots/tcs-cfge-error-1.png
      :alt: A window headed Something is wrong with the configuration.,
            saying in orange: "shunt": port 99999 is not a port -- a port is 1
            to 65535, and 0 is "whichever one is free", which a
            configuration cannot mean. Under it, in grey, it says the node
            is drawn in orange and nothing has been lost. Copy and OK buttons.

      The value is taken, and the window says what is wrong with it. Press
      **OK**.

#. .. figure:: shots/tcs-cfge-error-2.png
      :width: 100%
      :alt: The bar, its Undo button reading set address of "shunt" and a new
            button 2 errors; on the sheet the shunt, marked 2, is drawn orange.

      The ``shunt`` is drawn orange (2), and the bar has a ``2 errors``
      button: the port, and the simulator's file, which cannot simulate a
      device on that port.

#. .. figure:: shots/tcs-cfge-error-3.png
      :width: 100%
      :alt: The 2 errors button pressed, marked 3, and under it a menu of
            two lines: the shunt's port, and one starting
            battery-sim.yaml:97: saying the shunt cannot be simulated.

      Press the button (3): its menu lists the errors.

#. .. figure:: shots/tcs-cfge-error-4.png
      :width: 100%
      :alt: The shunt's window: its name, its type network, the same
            sentence about port 99999 in orange italic, and its fields --
            protocol udp, address 127.0.0.1, port 99999 and the rest --
            with, under them, the heading simulated sensor and the
            simulator's settings in two columns, in italic.

      Choose the first. The ``shunt`` is selected in the middle of the
      sheet and its window opens, saying the same thing in orange. Put the port
      right there, or press Undo (see `Undo and redo`_).

Concerns
--------

A **concern** is a shape that might be a mistake and might be meant: a
terminal with nothing linked to it, a vehicle node a stream arrives at and
nothing leaves, one something leaves and nothing arrives at. None of them
stops a configuration being read, and all are normal while a diagram is being
drawn, so they are counted rather than refused, and not at all while the
configuration has one node or none. What ``tcs-verify`` warns of is counted
with them, in its words: a node joined to nothing at all, and a node whose
required fields are not all filled in yet. tcs-cfge does not call either an
error, since every node is both when it is placed, but the vehicle refuses
a configuration that still has them.

**N concerns** on the bar opens a list with a line a concern, each with
**Go to it**, which selects the node, scrolls to it and opens its window, and
**Set aside**. A concern set aside moves to the **N set aside** list, where
**Take up again** moves it back. Setting aside is an edit, so Undo takes it
back, and it is written in the configuration's ``tcs-cfge`` section, so that
whoever opens the file next sees the same decision. It is kept by node and
kind of concern: a concern that stops applying leaves both lists by itself.
An open list is written again after every edit, Undo and Redo, as the
errors' menu is, so it never shows a concern that has gone or leaves out
one just raised.

A terminal with nothing linked to it is the warning ``tcs-verify`` gives for
it (see "terminal" in the tcspecial manual), and is settled by marking the
terminal optional rather than by setting it aside: the mark is in the
configuration, where ``tcs-verify`` reads it. These come after the other
concerns, under the heading **Terminals with nothing linked to them**, each
page's under a heading of its own, **The top page** first and then each
subdiagram's. Each has **Mark optional** in place of **Set aside**, which
writes ``moc-in-optional: "true"`` or the like on the node; Undo takes it
back. Below them, under **Terminals marked optional, meant to be left
unlinked**, are the terminals already marked, by page in the same way, each
with **Unmark**; they are not counted on the button. **Go to it** on any of
them opens the node's page, if it is a subdiagram's, with the node a third of
the way down the window, and opens the node's window. A node's window also
has a tick box for each of its terminals, ``world-in-optional`` and so on,
which does the same as the two buttons. On the sheet, each terminal with
nothing linked to it and not marked is drawn yellow, with a dot at each
corner and halfway along each side, and its arrow black.

.. figure:: shots/tcs-cfge-unlinked.png
   :target: shots/tcs-cfge-unlinked.png
   :alt: Part of the thermostat example's thermostat-common page: the
         sensors temp_1, temp_2 and temp_3 and two computations beside
         them. temp_2's lower terminal, moc-in, and gpio-out-tmass1's,
         moc-out, are yellow boxes with black dots at their corners and
         black arrows; every other terminal is a pale outlined box.

   Two terminals with nothing linked to them and not marked optional,
   drawn yellow: ``temp_2``'s ``moc-in`` and ``gpio-out-tmass1``'s
   ``moc-out``.

.. figure:: shots/tcs-cfge-concerns.png
   :target: shots/tcs-cfge-concerns.png
   :alt: A window headed Things that might be wrong. Under the heading
         Terminals with nothing linked to them, and under it Subdiagram
         "thermostat-common", two rows, for gpio-out-tmass1's moc-out and
         temp_2's moc-in, each with Go to it and Mark optional buttons.
         Under Terminals marked optional, meant to be left unlinked, and
         the same subdiagram heading, three rows, for gpio-out-tmass2's
         moc-out and temp_1's and temp_3's moc-in, each with Go to it and
         Unmark. Copy and Close buttons at the foot.

   The list of concerns on the thermostat example, with two of its marks
   taken off.

What tcs-cfge refuses
---------------------

Some things are refused at once rather than counted, because they are slips
of the hand rather than decisions about the vehicle: the lines described under
`Drawing a line`_, a rename to a name that is taken or cannot be a name, a
node dragged out of its pane. A refused rename says why under the name field,
and the window will not close until the name is put right or cleared.

Saving
======

Autosave
--------

With **File -> Autosave** checked, every edit is written as it is made. With
it unchecked, edits are written by Save and by the way out of the program, and
not before -- for trying a change and keeping it only if it works. The undo
history is written after every edit either way, which is what lets an
unsaved edit survive a crash (see `Crash recovery`_). Checking Autosave again
writes at once whatever was waiting.

.. figure:: shots/tcs-cfge-not-saved.png
   :width: 100%
   :alt: The bar with Autosave off: an Undo button reading comment on
         "bus_volts", 1 edit can be undone, and not saved.

   With Autosave off, the bar says ``not saved`` until Save writes the edit.

The setting is kept as ``<autosave>`` in ``~/.tcs/tcs-cfge/preferences.xml``,
``true`` or ``false``, and is on by default.

.. figure:: shots/tcs-cfge-file-menu.png
   :alt: The File menu open: Open... with Ctrl+O and Close with Ctrl+W,
         then Save, Save as..., Autosave with a tick beside it, then Edit
         sensor/actuator groups and Edit simulated sensor/actuator groups, then Print...,
         then Exit.

   The File menu, with Autosave on.

Save and Save as
----------------

**Save**, on the bar or in the File menu, writes every file of the session
now. With Autosave on it is for retrying a write that failed once whatever
stopped it has been put right, and for rewriting a set of files a failure left
half new.

**Save as...** asks, in the desktop's own Save dialog, for a new name for the
top file, and writes every file of the session there: each included file
placed relative to the new top file as it was to the old, so the include
paths still find them, and the simulator file beside the new top file under
its own name. Before writing over files that are already there it lists them
in a **Replace files** window, with **Cancel** and **Replace**, and writes
nothing until answered. The session carries on in the new files, with its
undo history; the old files' history is thrown away.

What is written
---------------

A save changes only the lines an edit changed, in every file it writes.
Comments, blank lines, the order of keys and the quoting of values stay as the
file had them, and a save with no edit leaves every file as it was, byte for
byte. One change is unavoidable: XML cannot hold two hyphens in a row inside
a comment, so a run of hyphens in a comment written to an XML file becomes
one.

Each file is written in the encoding it was read in: one read as UTF-16, with
a byte order mark, is saved as UTF-16 with the mark. A file tcs-cfge begins
is UTF-8, and so is a copy Save as writes in the other spelling. See
`Character encodings <tcspecial.html#character-encodings>`__ in the tcspecial
manual for the encodings each language's files may be in.

A configuration kept in both spellings -- ``vehicle.ytcs`` beside
``vehicle.xtcs`` -- is written in both, and so is each included file that has
both. tcs-cfge never makes the second spelling of a file that has only one.

Each edit is merged into what each file holds, so where the two spellings
already say different things -- one of them edited by hand, say -- an edit
does not make them agree. So tcs-cfge compares them as it starts, as
``tcs-verify`` does two files given together (see `the tcs-verify manual
<tcs-verify.html>`__), the files each includes with it, and where they
differ asks, before anything else, in front of the drawing. It lists each
difference at the line of the other spelling it is on, saying what each
says, and offers:

* **Rewrite**, which writes the other spelling whole from the one opened,
  so that both say the same; its comments and layout are then the
  editor's;
* **Keep both**, which leaves both as they are, every edit going to both
  and the differences staying;
* **Quit**, for opening the other spelling instead where it is the one
  that is right.

A read-only session lists the differences and changes nothing.

Where each node was drawn is written in a ``tcs-cfge`` section at the end of
each file, with the concerns set aside; tcspecial ignores the section. tcs-cfge
also writes into each configuration a reference to its schema -- in XML an
``xsi:noNamespaceSchemaLocation`` attribute, in YAML a
``# yaml-language-server: $schema=`` comment -- so that another editor can
check the file's shape. See `Schemas beside the tree
<tcs-cfge-design.html#schemas-beside-the-tree>`__.

When a write fails
------------------

A failed write is said twice: in orange and bold on the bar, where it stays
until a write succeeds, and in a small window headed *Something did not
work.*, which says the session is still open and nothing has been lost. Put
the cause right and press Save, or use Save as if the files cannot be written
where they are. The window appears once for each thing that goes wrong, not
once for each edit that fails the same way.

Printing
--------

**File -> Print...** prints the whole configuration, from the window of any of
its pages: the top page first, then each subdiagram's page, each once, as
pages of one PDF. Each page is headed by which it is: the configuration's
file name, or the subdiagram's name and the file it comes from. A page with
nothing on it is left out.

Each page is its working panes -- Physical, Sensors/actuators, Vehicle and
Gateway -- as the window draws them, without the selection lists down the
left, trimmed to the nodes and the lines between them, with a margin round
them and the panes' names along the top. A subdiagram's page takes in the
whole of its *outside* margin where a line reaches it. Nothing is drawn selected, and the
dividers' handles are left out.

The picture is made at full size, whatever the window's zoom, by moving the
view across the drawing a part at a time, each page drawn in turn in the main
window; the window shows it moving for a moment and takes no presses
meanwhile, and is put back as it was. The pages are written as one
PDF, ``tcs-cfge-print-<name>.pdf`` in the system's temporary directory, and opened in the desktop's PDF viewer -- ``xdg-open`` on Linux --
whose Print chooses the printer, the paper and the orientation, and shows
what will be printed first. Each page is a picture of the sheet, not text,
its heading apart: it prints as the window draws, colours and all.

Opening and closing
-------------------

**File -> New...** (Ctrl+N) begins a new configuration in the window, in
place of the one there. The desktop's Save dialog asks what to call it; a
name with no extension is given ``.ytcs``, and one ending in ``.xtcs`` is
written in XML. Nothing is written until the first edit, as for a name on
the command line that is not there yet. A file of that name already there is
refused, said in an alert, and left as it is: open it with **Open...**
instead.

**File -> Open...** (Ctrl+O) opens another configuration in the window, in
place of the one there. The desktop's Open dialog asks for it: choose one
configuration, ending in ``.ytcs`` or ``.xtcs``, and, to edit its simulator's
settings too, its simulator file, ending in ``.yaml``, as the command line
takes them. Files that cannot be opened are said in an alert, and the
configuration open before is still open, unchanged.

**File -> Close** (Ctrl+W) puts the configuration away. The window stays,
saying that no configuration is open, with only **New...**, **Open...** and
**Exit** to choose.

Any of them, when the files do not have everything, first makes the offer Exit
makes (see `Leaving`_), with **Save and close**, **Save as and close...**,
**Close without saving** and **Stay**. The windows about the configuration --
its subdiagrams' pages, its nodes' windows, the groups -- close with it, and
its undo history is deleted, as on a tidy exit. A configuration opened is
started as one named on the command line is, its problems asked about first.
With ``--read-only``, every configuration opened is read-only too.

**File -> Open recent** lists the last ten configurations opened, begun or
saved somewhere else with **Save as...**, newest first, each with its
simulator file where it was edited with one, which opens with it. It is
kept in ``~/.tcs/tcs-cfge/recent``, beside the settings. One that is no longer
there is said, and taken off the list; **Clear the list** empties it.

Finding a node
--------------

**Edit -> Find...** (Ctrl+F) puts a bar at the top right of the drawing.
Type part of a node's name and press Return, or **Next**: the next node,
on any page, whose name has it, in any case, is shown in the middle of its
page and chosen, its subdiagram's page opened where it is on one. The bar
says which match it is, *2 of 5*, and its whole name. Each press goes on to
the next, round to the first after the last, by the nodes' whole names, so
that the top page's come before a subdiagram's. **Edit -> Find next** (F3)
does the same with the bar put away. Escape or **Close** puts the bar away.
Unlike choosing an error, Find does not open the node's window, so that
going through many matches does not leave a window for each.

Leaving
-------

**File -> Exit** leaves at once when the files have everything. When they do
not, a window says *There are changes the files do not have.* and offers:

* **Save and leave**, which leaves only if the save succeeds;
* **Save as and leave...**, for files that cannot be written where they are;
* **Leave without saving**;
* **Stay**.

and **Copy**, which puts what the window says on the clipboard.

.. figure:: shots/tcs-cfge-leave.png
   :alt: A window headed There are changes the files do not have., saying
         that saving writes the configuration and, where this session was
         given one, the simulator's file beside it. Buttons Stay, Copy,
         Leave without saving, Save as and leave... and Save and leave.

   File -> Exit with Autosave off and an edit not yet saved.

**Leave without saving** lets the edits go: the files keep what they last
had, and the history goes with the session, as it does on any tidy exit, so
the edits are lost.

However else tcs-cfge ends -- by Exit, or by its windows being closed -- it
then tries once more to write whatever the files do not have, and says on the
error output whether it did. If that last write fails, the error output says
where the session's history is, since it is then the only copy of the work.

Undo, redo and crash recovery
=============================

Undo and redo
-------------

Every change to the configuration or the simulator file is an edit, and
**Undo** and **Redo** on the bar take it back and put it again, each naming
the edit it would act on. A gesture is one edit however much it changes:
deleting a node with its lines, arranging a page, writing a value to every
device of a group. Selecting, opening windows, moving a divider and zooming
are not edits. Undo also covers placing the ground station a new
configuration starts with.

Going on from the example under `Errors`_:

#. .. figure:: shots/tcs-cfge-undo-1.png
      :width: 100%
      :alt: The bar: an Undo button reading set address of "shunt", a
            greyed Redo arrow, 2 errors, and 1 edit can be undone; the
            shunt below, orange and selected.

      The last edit set the shunt's address, and the Undo button says so.

#. .. figure:: shots/tcs-cfge-undo-2.png
      :width: 100%
      :alt: The bar: a greyed Undo arrow, a Redo button reading set
            address of "shunt", no errors button, and 0 edits can be
            undone; the shunt below no longer orange.

      Press it. The address is put back and written, the errors go, and
      **Redo** offers to set it again.

The history
-----------

The undo history is kept on the disk, not beside the configuration but in
your state directory: ``$XDG_STATE_HOME/tcs-cfge`` where ``XDG_STATE_HOME`` is
set to an absolute path, ``~/.local/state/tcs-cfge`` otherwise. Each
configuration's history is a YAML file named for the configuration's stem and
a digest of its absolute path, such as ``graph-3f91c2d4e5f60718.yaml``, and it
says inside which configuration it belongs to. With it is kept how far into
the history the files go, and a SHA-256 digest of each file as tcs-cfge last
wrote or read it.

It is written after every edit, and deleted when tcs-cfge exits cleanly having
written everything. It is kept after a crash, a kill or a machine going down,
and after an exit whose last write failed. Histories more than a week old,
and those whose configuration is no longer there, are deleted when tcs-cfge
next starts.

Crash recovery
--------------

When tcs-cfge opens a configuration that has a history -- which means the last
session on it did not end cleanly -- it holds the history to the files: each
must still match the digest the history holds for it.

* If they all match, the history becomes this session's, so Undo reaches back
  past the crash, and every edit it holds that the files do not -- made with
  Autosave off, or whose write failed -- is put back at once, without asking,
  and written if Autosave is on. The bar says how many edits were put back.
* If any file has been changed by something else since, the history no
  longer describes it, so it is discarded and the bar says so. The files are
  left as they are; what is lost is the undo.

A history written by an older tcs-cfge that kept no digests is discarded the
same way.

.. figure:: tcs-cfge-recovery.svg
   :alt: A flow chart. tcs-cfge opens a configuration. Is there a history of
         an earlier session on it? No: the session starts with an empty
         history. Yes: does every file still match the digest the history
         keeps for it? Yes, in a box with a solid border headed Recovered:
         the history becomes this session's, Undo reaches back past the
         crash, every edit the files do not have is put back at once and
         written if Autosave is on, and the bar says how many. No, in a box
         with a dashed border headed Discarded: a file was changed by
         something else, or the history keeps no digests; the history is
         thrown away and the bar says so, and the files are left as they
         are.

   What tcs-cfge does with an earlier session's history as it opens a
   configuration.

.. figure:: shots/tcs-cfge-recover.png
   :width: 100%
   :alt: The bar: an Undo button reading set offset of "bus_volts", 2
         edits can be undone, and in green: 2 edits not saved when tcs-cfge
         last stopped put back, and saved.

   The battery example opened after a session that changed ``bus_volts``
   twice with Autosave off and then stopped without saving. Both edits are
   back, written, and can be undone.

Read-only sessions
==================

``tcs-cfge --read-only thermostat.ytcs`` shows a configuration and changes
nothing. The controls that would change something are greyed rather than
hidden -- Undo, Redo, Save, Save as, Autosave, Arrange, the nodes' Edit and
Delete -- and nodes stay where they are when dragged. What the files arrived
with is still checked and said as the session starts. Nothing is written: not
the configuration, not the simulator file, not a history, and no other
session's history is recovered, pruned or deleted.

Where tcs-cfge keeps things
===========================

Preferences
    ``~/.tcs/tcs-cfge/preferences.xml``: the shares of the panes and of the
    selection lists, and ``autosave``. The directory and file are made the
    first time tcs-cfge runs, the file with the defaults and comments saying
    what each element is. It is rewritten whenever a divider is moved or
    Autosave is changed. A file that is missing, unreadable or hand-edited
    into nonsense leaves the defaults in place and says so on the error
    output; tcs-cfge still starts. A ``config.xml`` in the same directory,
    the file's earlier name, is read when ``preferences.xml`` is absent.
    tcspecial's visual window reads the same file, so it divides its panes
    where your editor does, but never writes it.

Undo histories
    ``$XDG_STATE_HOME/tcs-cfge`` or ``~/.local/state/tcs-cfge``: see `The
    history`_.

Node descriptions and schemas
    What node types there are, which terminals each has and what each may be
    told comes from a tree of descriptions, one YAML or XML file per entry in
    the lists, under ``nodes``; beside it, under ``schema``, are a JSON Schema
    and an XML Schema for the descriptions themselves. tcs-cfge uses the first
    of these directories that
    exists: ``$TCS_CFGE_DATA``; ``$XDG_DATA_HOME/tcs-cfge``, or
    ``~/.local/share/tcs-cfge`` where that is not set; ``share/tcs-cfge`` one
    level up from the directory tcs-cfge's own executable is in;
    ``/usr/local/share/tcs-cfge``; ``/usr/share/tcs-cfge``; and
    ``tcs-cfge/share`` and ``share`` under the working directory, which is what finds a
    checkout's own. A description file that cannot be read is reported on
    the error output and the rest of the tree is still used. See `The
    description tree <tcs-cfge-design.html#the-description-tree>`__.

In the configuration itself
    The ``tcs-cfge`` section at the end of each file: where each node was
    drawn and which concerns were set aside. In the simulator file: where
    each physical component was drawn and on which page.

Installed, tcs-cfge is ``bin/tcs-cfge`` with its descriptions in
``share/tcs-cfge`` under the same prefix, ``/opt/tcs`` by default, and the
XTCS, YTCS and simulator schemas in ``share/tcspecial/schema``, which is
what ``make install-data`` puts there. ``cargo install --path tcs-cfge``
installs only the program, so the data needs ``make install-data`` as well;
see `the tcspecial manual <tcspecial.html>`__.

See Also
========

* `TCS Design and Documentation <manual.html>`__, the summary that leads to
  each program's manual.
* `The tcspecial manual <tcspecial.html>`__: the flight software and the
  configuration files tcs-cfge edits.
* `The tcs-sim manual <tcs-sim.html>`__: the simulator and its file, including
  the physical model drawn in the Physical pane.
* `The tcs-verify manual <tcs-verify.html>`__: the checks tcs-cfge reports.
* `The tcs-moc manual <tcs-moc.html>`__: the ground station a configuration is
  run against.
* `The design <design.html>`__, in particular `What is checked before
  anything runs <tcspecial-design.html#what-is-checked-before-anything-runs>`__, `The
  undo history <tcs-cfge-design.html#the-undo-history>`__ and `The editor is
  lazy <tcs-cfge-design.html#the-editor-is-lazy>`__, for why tcs-cfge works as
  it does.
