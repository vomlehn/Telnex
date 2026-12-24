==============
tcs-sim Manual
==============

.. contents:: Contents
   :depth: 2
   :local:

Introduction
============

tcs-sim simulates a vehicle's devices: for each one a configuration names, it
answers as the device would -- over UDP, or on a kernel dummy device -- with
the packets, timings and errors its simulator configuration asks for. It is
started with tcspecial and tcs-moc, as Running the Programs, in `the tcspecial
manual <tcspecial.html#running-the-programs>`__, describes, and tcspecial's
simulation mode, stated in the simulator file, says which devices it
stands in for.

.. figure:: tcs-sim-between.svg
   :alt: tcs-sim, tcspecial and tcs-moc side by side, from left to right,
         on the thermostat example. tcs-moc starts the other two and asks tcs-sim, at its
         tcs-sim.ready address, whether it is ready; it sends tcspecial
         commands and takes its telemetry. tcs-sim has a panel for each
         simulated device: the sensors temp_1, temp_2 and temp_3, and the
         heater switches gpio-out-tmass1 and gpio-out-tmass2. Arrow 1: the
         sensors send readings to tcspecial over UDP at each device's
         sim_address. Arrow 2: tcspecial's thermostat sends the switches on
         or off. Inside tcs-sim the switches drive the zone's heater inputs
         in the physical model's world, and the sensors read the zone's
         temperature. Arrow 3: the person at tcs-sim's window enables and
         disables devices and changes their sizes and intervals.

   Where tcs-sim sits, in the thermostat example. tcspecial reaches each
   simulated device where it would reach the device -- here its
   ``sim_address`` -- and cannot tell tcs-sim from the hardware. The sensors'
   readings (1) come from the simulator's world, which the heater switches
   tcspecial drives (2) warm, so what tcspecial reads follows from what it
   decided. The window (3) is how a person changes what tcs-sim does while it
   runs: see `Step by step`_.

The tcs-sim window
==================
One panel per simulated device, in a grid, and a ``Quit All`` button at the
foot of the window. Nothing in the window names a device or fixes how many
there are: the two configuration files decide that, so a device added to or
removed from them adds or removes a panel.

Simulating several configurations together, as the lander's two do, tcs-sim
shows each one's panels in a box of its own, one above the next, in the
order the command line names them: "TCSpecial A" for the first, "TCSpecial
B" for the second, each label inside its box at the top left. Within a box
the panels are three across in their names' order, and each panel's number
is its device's place in its own configuration.

SIGHUP, SIGINT and SIGTERM do what ``Quit All`` does: every device stops and
its simulated device is cleared, and then tcs-sim exits with the status a shell
gives a program the signal ended, 128 more than the signal's number -- 130 for
SIGINT. A second signal, for a stop that is taking too long, ends tcs-sim at
once with status 1 and clears nothing.

Each panel shows, from the top:

the name, the number and the status
  The number is the device's place in the configuration, as tcs-moc's
  panels show it, so the two windows name the same device the same way. The
  status says ``Running`` while the device is sending and ``Stopped``
  while it is not, in black for the one and in bold orange for the other.

how the device is reached
  The same description tcs-moc's panels carry for the handler at the other end
  of the link.

A device's packet and segment sizes and the intervals between its packets
and between their segments are not shown: they are the simulator
configuration's, set there and read once (see `The Simulator
Configuration`_ below). A segment is a piece of a packet, so a simulator
configuration stating a segment larger than the packet it is given is
refused as it is read, by tcs-sim and by tcs-verify alike, naming the
device.

Below them are the two buttons -- one to start and stop the device, described
under `Starting and stopping a device <tcspecial.html#starting-and-stopping-a-device>`__, and ``Configuration``, described
under `Seeing what was read <tcspecial.html#seeing-what-was-read>`__ -- and then three lines:

``Sent``
  When the last packet went, a colon, and what it was: a reading as its value in
  its unit, a signal as its state -- a lander's ``landed`` or ``not landed`` --
  a lander's ratings as each reads, ``87.5%, Autoland, 10:03:12``, and anything
  else as its first few bytes, as in ``Sent: 10:00:03: 292.0875 K``. Nothing
  sent yet ends the line at its time. A part the vehicle drives sends nothing,
  and this line says what it is doing instead, in words, naming the heater it
  switches in the physical model: ``heating`` or ``off``, and ``disabled, so
  off`` while its panel has it disabled -- see `Starting and stopping a device
  <tcspecial.html#starting-and-stopping-a-device>`__. A switch joined to a
  ``heater`` component's ``on`` is named by the component, as in ``heater_1:
  heating``; one joined to a thermal mass's own ``heater_1`` or ``heater_2``, as
  in the thermostat example, by the mass and the input, as in ``zone.heater_2:
  off``, so that a zone's two heaters' panels never say the same thing. A driven
  part that is not a heater says ``on`` where a heater says ``heating``, or
  ``at`` the value it is held at.

``Recv``
  When the last packet arrived, a colon, and what it was -- for a device
  that answers requests, or one something aboard drives, such as a heater a
  thermostat switches or a lamp a rectangular wave flashes. A device that
  only sends of its own accord is never spoken to, so this line is left
  blank for it rather than showing
  ``--:--:--`` for the whole run. The line stays so that every panel is the
  same shape; it is the two items on it that go.

  Tcs-moc's panels do the same thing in the other direction: a handler whose
  device sends of its own accord is never asked anything, so its ``Last
  sent`` line is blank.

``Pkts``
  How many packets have gone and arrived since the device started. The
  arrived half is there for a device that answers requests or is driven,
  as the ``Recv`` line is and for the same reason: a device that only sends
  of its own accord is never spoken to, so a count of what arrived could only ever read nought.
  A part the vehicle drives sends nothing, so its count stays at nought;
  what the vehicle sends it is counted, but not shown.

The times and bytes are the simulator's own account of what it did, where
tcs-moc's panels show the same transfers as the spacecraft reported them. Two
panels disagreeing about one transfer is worth knowing about, which is why
both are shown the same way.

The lander's pane
-----------------
Where the world has a ``lander``, tcs-sim's window has a pane for it at the
left of the device panels, the window opening wide and tall enough for
both. From the top:

* The landscape, drawn to scale with positive X to the right and positive Y
  up: a black sky with stars, the same for one landscape each
  time, as many and as bright as the night sky's to the sixth magnitude --
  a few bright ones as small disks and many faint ones as single points,
  dimmer the fainter; the ground, filled grey with a little brown below its line; the
  pad, a level white line with an upright mark at each end and a light
  flashing on top of each mark; and the lander
  where it is, in white with thin black lines, so that it shows against
  the sky and the ground alike. What it is doing is said in its top
  corner, *Flying* -- *Flying - autoland engaged* while Autoland flies
  it -- *Landed* or, on a crash, *On the Moon, no one can hear you
  CRASH!*, and while it stands on the pad, landed, a smiling face
  is drawn over it, gone as it lifts off again. Each landing is rated in
  the opposite corner as *Efficiency N%*: the least propellant any pilot
  could have landed with from where the lander was taken -- from Autoland
  as the joystick was first taken, or from the flight's start where nobody
  took it -- over what was used, so that a landing from far away is
  measured as fairly as one from near. Where Autoland flew it after the
  flight's first two seconds, the rating says *w/ Autoland*: a flight that
  starts by itself is Autoland's until the joystick is taken, and taking
  it at once is flying it by hand. The rating stays until the lander starts
  again or lifts off the pad, and then fades over three seconds. A crash
  is not rated, and nor is anything flown after a lift-off from the pad:
  rating begins again with the next flight the lander starts. In a web page on a small screen, while none of the
  panels is on the screen and nobody is flying the lander, the top of the
  picture says how to reach them: *Drag up for the MOC's view, 1.3 s late*,
  *Drag left for the Moon's, live*.
* The fuel left, as a percentage and as a bar.
* The lander's X and Y position, velocity and acceleration, each with its
  unit, and beside them:
* The joystick, where the world has one: a square, its dead zone, with a
  rectangle, as thick as the square is wide, extending from its left, right
  and top -- the lander has no thrust down, so nothing below -- each hatched
  along its outside a tenth of its travel apart. Press on the square, or
  within a fingertip's reach of it, and drag: each axis reads on its own,
  nought while the pointer is within the square's span along it, rising in a
  straight line to one across a rectangle, positive to the right and up, and
  held at one beyond it, so that a drag on a diagonal moves both; below the
  square, Y stays nought. At rest a plus is drawn across the square; held, two
  lines track the pointer instead, a vertical one across the left and right
  rectangles, from end to end, and a horizontal one across the top rectangle,
  from halfway up the square to its far end. When the button is let go the
  plus comes back and both axes read nought. The joystick's X, from minus one
  to one, and Y, from nought to one, are what its ``x`` and ``y`` give out,
  for the vehicle to read through the simulated sensors joined to them. When
  the window opens, and each time the lander starts again -- after a
  crash, from the pad, or by Restart, and even while Autoland flies it --
  unless a hand is on the joystick then, the joystick beckons: its square flashes orange
  inside a flashing ring, and "Click or tap, and drag, to control" is written
  above and to its right, with an arrow pointing down to the square. Taking
  hold of the square, or pressing Pause or Autoland, ends it.

At the foot of the pane are two buttons:

``Pause`` and ``Resume``
  Halt the simulated world, and set it going again from where it stood --
  the joystick takes nothing meanwhile: the
  lander hangs where it is, its fuel and speeds unchanged, its flashing
  lights, the pad's and the joystick's beckoning too, held as they were,
  and the sensors go on reporting it there. The time spent paused is left out of the
  world's time.

``Autoland`` and ``Stop Autoland``
  Have tcs-sim try to land the lander, flying it through the joystick as a
  pilot would -- so through the vehicles, as a pilot's commands go: up to a
  height clear of the ground between it and the pad, across to above the
  pad, and down onto it, slowing to a metre a second at touchdown. A
  landing is not certain: the fuel can run out. The joystick's lines show
  where it holds the stick; taking hold of the joystick hands it back to
  you, and a landing stops it; once landed, the lander can be flown off
  the pad again by hand, and landed again. A crash does not: it lets go
  while the lander lies crashed, and flies the next flight once the lander
  starts again, by Restart or by itself.

  The autopilot flies every flight the lander starts again by itself: after a crash, once the lander's pause has run, and
  after a landing, once it has stood on the pad for its pad wait, 10 s,
  with nobody lifting it off meanwhile -- unless a hand flew any of the
  flight just ended, taking hold of the joystick or switching Autoland
  off. So a visitor who lets go at touchdown keeps the next flight, a
  booth nobody is at flies itself again once a flight nobody flew has
  ended, and anyone who takes the joystick takes over, Autoland going
  off. Greyed out where the world has no joystick.

Each of the lander's engines shows a plume while it fires -- the bottom
engine's below its nozzle, a side thruster's out of the body's side, away
from the way it pushes -- a warm off-white core in a pale orange glow,
longer and brighter the harder it fires, as its throttle says: the
joystick's value as the vehicle passes it on to the thruster, as the
engine burns it, so that the bottom engine, lit, shows no less than a
tenth. None shows once the fuel is gone or the lander has crashed;
standing on the pad, a plume shows while its engine burns.

A crash on the display explodes. A fireball, its size in proportion to the
fuel left, swells from the lower part of the lander and fades over the
pause, and the lander's debris flies from where it met the ground, spread
over ninety degrees either side of the ground's perpendicular there, at a
speed in proportion to the square of the speed it hit at; each fragment
tumbles, and stops, half buried, where it lands. A crash off the display
shows nothing.

A lander that states ``appearance: sleigh`` is drawn as a sleigh instead:
a green sleigh on gold runners with Santa Claus in it and his sack behind
him, fitted to its outline, which is what meets the ground. The sack
empties as the fuel burns, the presents delivered: full with a full tank,
half its size with an empty one. Its plumes
are sparkles, yellow ones in place of the glow and white ones in place of
the core, scattered afresh eight times a second, more of them the harder
the engine fires; its white strobes are one lantern, on the sleigh's front
curl; it has no green light; and a crash's debris is wrapped presents, in
vermillion, sky blue and reddish purple, each tied with a yellow ribbon
and bow, flying and tumbling as fragments do. Now and then a reindeer
gallops across the sky behind it: one in each thirty seconds of the
window's clock, at a moment and a height drawn at random above the
highest ground, leftward or rightward, taking twelve seconds to cross.
In each run of seven reindeer one, drawn at random, has a red nose in a
glow of its own; the rest have black ones. The reindeer is decoration, on
the window's clock, which stops while paused: the flight knows nothing of
it, and tcs-sim's window and a ground station's each fly their own. Its
stars twinkle, one in each 1.5 s or twice as fast, not in step, and about
one in five is red and one in five green; see "Xmas Lander" in the lander
design for how they are drawn. It has sound: sleigh bells at each
stride of a reindeer's gallop, panned to where it flies; "Ho ho ho!" on a
landing; and a thump on a crash. Sound is on when the pane opens, and the
pane's Sound button, beside Pause and Autoland, turns it off and on.
tcs-sim plays it through the desktop's default sound output; where there
is none, it says "Xmas Lander plays no sound" and why, once, on its
standard error, and the pane has no Sound button. It
says "Ho ho ho! Landed" on the pad, and "On Christmas Eve, everyone can
hear you CRASH!" for a crash. Its flight and its fireball are the
lander's. Xmas Lander, in the examples, is the lander example drawn so.

A lander that states a ``chimney``, a height, has a brick chimney as wide
as the pad standing on it, whatever its appearance: the chimney's walls
rise straight up from the pad's ends, its top is the pad, and its walls
are ground, which a lander flown into them crashes against. The window
draws it in bricks, from where the pad is stated to its top, a little
narrower below its crown, with the pad's two lights on its top's corners
in place of the pad's end marks. A sleigh's chimney is dressed for
Christmas: a garland hung in swags along its crown, no swag wider than
45 m, a gold bauble on each hook, and stockings hung from under the crown,
one for each 40 m of the shaft's width and at most five, in turn
vermillion, green and purple, each with a white cuff; a shaft too short
for a stocking has none. They are only drawn: the walls are what a sleigh
meets.

The pane watches the world without starting it: until a simulated device
first asks the world anything, which is when its run begins, the pane shows
the lander where it starts, and the joystick, moved, is held where it is
put.

The Controls and displays pane
------------------------------
Where the world has a control, a constant or a display, tcs-sim's window has
a pane for them at its left, *Controls and displays*, each under its name in
the order the simulator file lists them. Each is worked or read as the table
below says, and its picture shows an example of it: one, but for the bar
graph, which shows one in range each way it may lie and one past its max. A
constant and an indicator light stand on their name's line, to its right. Nothing in the pane says anything by colour alone; see
`Accessibility <accessibility.html>`__ for the keyboard, screen readers and
larger text.

.. list-table:: The controls and displays: what each looks like, and how it
   is worked or read
   :header-rows: 1
   :widths: auto

   * - Kind
     - Pictured
     - Worked or read
   * - Toggle switch
     - .. image:: shots/tcs-sim-controls-toggle-switch.png
          :width: 200px
          :alt: A toggle switch, heater_enable, with its lever up: on.
     - Up for on, down for off; the word left showing, ON or OFF, says
       which. Click it, or press Space or Enter once it has the keyboard,
       to throw it over.
   * - Selector switch
     - .. image:: shots/tcs-sim-controls-selector-switch.png
          :width: 200px
          :alt: A selector switch, fan_speed, with six positions, idle to
                boost; its pointer aims at max, which is set in bold.
     - The pointer and the name in bold say which position is chosen.
       Click a name to turn to it; click the knob to turn one position
       clockwise, round from the last to the first; or use the mouse wheel
       over the knob, or the up and down arrow keys, which stop at either
       end.
   * - Constant
     - .. image:: shots/tcs-sim-controls-constant.png
          :width: 200px
          :alt: A constant, gain, beside its name: 1250 on a grey plate,
                and u16, its type, in small letters.
     - Its value, with its type in small letters. Nothing moves it.
   * - Slider
     - .. image:: shots/tcs-sim-controls-slider.png
          :width: 200px
          :alt: A slider, level, at 42, its value beside its name, its
                knob on a track with a scale from 0 to 80 under it.
     - Its value is beside its name. Drag the knob or click the track; the
       mouse wheel and the arrow keys move it a step at a time, up and
       right for more. It cannot be moved out of its range.
   * - Indicator light
     - .. image:: shots/tcs-sim-controls-indicator-light.png
          :width: 200px
          :alt: An indicator light, pump, beside its name, lit: a green
                lens with a glow, and RUNNING in bold.
     - Lit, its lens is filled with a glow and its label is in bold; unlit,
       its lens is white and its label plain. With ``show_labels: false``
       its labels are left out, and its lens alone says which.
   * - Bar graph
     - .. image:: shots/tcs-sim-controls-bar-graph.png
          :width: 200px
          :alt: Three bar graphs, each with its value beside its name:
                tank_level at 31 of 0 to 50, in range, filled blue part way;
                fan_load at 130 of 0 to 100, past its max, striped yellow
                and black with an arrow inside its right end pointing
                right; and pressure, lying up the pane, at 70.5 of 0 to 83,
                in range, filled blue from the bottom.
     - Its value is beside its name, and the bar is filled as far as it
       goes. Past either end of its scale -- out of range -- the whole bar
       is striped yellow and black, and an arrow inside it at that end
       points the way the value went. Full at its max and empty at its min
       are in range.

Press Tab to move from one control to the next, and Shift+Tab to go back; a
blue ring shows which one the keys work.

Step by step
------------
What the window shows as the commonest things are done with it, on the
thermostat example (``examples/thermostat``), whose five panels are the
three temperature sensors and the two heater switches of the figure in the
`Introduction`_. The times are the simulated run's: it starts at 10:00:00,
and each sensor sends a reading a second, its ``packet_interval``. The
pictures are made by ``make screenshots-tcs-sim`` from the program's own
window, drawn without opening it.

**Enabling a sensor**

#. .. figure:: shots/tcs-sim-open.png
      :alt: The tcs-sim window on the thermostat example: two rows of
            panels -- gpio-out-tmass1,
            gpio-out-tmass2 and temp_1, then temp_2 and temp_3 -- each
            Stopped, with an Enable button, and Quit All at the foot.

      The window as it opens. Every device is ``Stopped`` -- its simulated
      device is made, so tcspecial finds it, but nothing goes over it -- and
      each panel offers ``Enable``. The heater switches' first line says what
      they are doing; the sensors' says ``Sent: --:--:--``, nothing having
      gone yet.

#. .. figure:: shots/tcs-sim-enable-2.png
      :alt: The temp_1 panel, now Running in black, its button reading
            Disable, its Sent line still --:--:-- and Pkts: 0 sent.

      ``Enable`` pressed on ``temp_1``. The status is ``Running`` and the
      button offers ``Disable``; no reading has gone yet.

#. .. figure:: shots/tcs-sim-enable-3.png
      :alt: The temp_1 panel three seconds later: Running, Sent: 10:00:03:
            292.0875 K, and Pkts: 3 sent.

      Three seconds on. ``Sent`` gives the time of the last reading and
      what it was: the zone's temperature, read back from the sensor's
      bytes as tcspecial's conversion reads them, in kelvin -- as tcs-moc
      shows the value made of it -- and ``Pkts`` counts three. A signal
      shows as its state, ``landed`` or ``not landed``, a lander's ratings
      in words, and what the vehicle sent a part
      it drives as the value or whole number it drives it to; anything
      else, or anything that does not read as what it should be, as its
      bytes in hexadecimal.

**Switching a heater**

#. .. figure:: shots/tcs-sim-heater-1.png
      :alt: The gpio-out-tmass1 panel: Stopped in bold orange, an Enable
            button, and the line zone.heater_1: disabled, so off.

      The heater switch ``gpio-out-tmass1`` as it opens. It drives the
      zone's ``heater_1``, so its line names that heater --
      ``gpio-out-tmass2``'s says ``zone.heater_2`` -- and disabled -- its
      button is its power -- it is off whatever it is sent.

#. tcspecial's thermostat switches it on. Nothing changes on the panel or in
   the zone, so the panel is drawn as above: a disabled heater stays off.
   What it was sent is kept.

#. .. figure:: shots/tcs-sim-heater-2.png
      :alt: The same panel after Enable: Running in black, a Disable
            button, and the line zone.heater_1: heating.

      ``Enable`` pressed. The ``on`` it was sent is applied at once --
      ``zone.heater_1: heating`` -- rather than at the thermostat's next
      decision, which comes only when the decision changes.

#. .. figure:: shots/tcs-sim-heater-3.png
      :alt: The same panel after the vehicle has switched it off: Running,
            and the line zone.heater_1: off.

      The thermostat switches it off, and the line says
      ``zone.heater_1: off``. A heater sends nothing, so its ``Pkts`` stays
      at nought throughout.

**A fault taking effect**

Faults are asked for in the simulator configuration, not in the window (see
`Fault injection`_ below). Here the thermostat example's file has one line
added to ``temp_3``'s entry:

.. code-block:: yaml

   simulated_devices:
     - type spi_tmass:
         - manufacturer unknown:
             - part unk-5:
                 - device: temp_3
                   silent_after: 3
                   accuracy: 0.25 K
                   group: zone_temps
                   lag: 6 s
                   noise: 0.02 K
                   offset: -0.3 K

``temp_2``, which has no fault, and ``temp_3`` are enabled together:

#. .. figure:: shots/tcs-sim-fault-1.png
      :alt: The temp_2 and temp_3 panels side by side, both Running, both
            Sent at 10:00:03 and both Pkts: 3 sent.

      Three seconds on, ``temp_2`` and ``temp_3`` have each sent three
      readings, and look alike.

#. .. figure:: shots/tcs-sim-fault-2.png
      :alt: The same two panels seven seconds later: temp_2 Sent at
            10:00:10 with Pkts: 10 sent; temp_3 still Running but still
            Sent at 10:00:03 with Pkts: 3 sent.

      Seven seconds later ``temp_2`` has sent ten, the last at 10:00:10.
      ``temp_3`` is still ``Running``, its link still open, but has sent
      nothing since its third: its ``Sent`` time has stopped, which is the
      sign a wedged instrument gives, and what tcspecial's handler for it
      sees is readings that have stopped coming.

#. .. figure:: shots/tcs-sim-fault-3.png
      :alt: temp_3's parameters popup scrolled to its foot: From the
            simulator configuration, packet_interval 1000 ms,
            segment_interval 1000 ms, segment_size 3 bytes, and under
            faults, silent_after 3 packets.

      ``temp_3``'s ``Configuration`` pressed, and its list scrolled to the
      foot with the mouse wheel: under ``faults``, at the end of what the
      simulator configuration said, is ``silent_after 3 packets``. The list
      is longer than the popup, and scrolls.

The Simulator Configuration
===========================
What simulating a device takes, which is not a property of the device: how
often it produces a packet, and how it divides one into segments. Only tcs-sim
acts on it, but for its ``gateway`` section, which a tcspecial built for
testing reads (see *Bit errors on the link to the ground*, below); tcs-moc
reads it too, to show what the tcs-sim it started is simulating, and does
without it if it is not there.

Every setting but ``simulate`` is optional, and **a setting written empty is a
setting not stated**: ``packet_interval: ""`` and no ``packet_interval`` at all mean
the same thing, so a file somebody has half filled in still loads. tcs-cfge
writes only the settings that hold a value, and a file it begins names each
device under its type and nothing else. A value that is there and wrong is
still refused, naming it.

.. code-block:: text

   simulated_device_groups        optional
     group                the name devices refer to, naming the entry
     simulate             true or false, for every device in the group
     enable               true for every device in the group to start
                          enabled; a device's own overrides it
     ...                  any of the settings below

   simulated_devices              a list of types
     type <type>          the type of device, as the tcspecial
                          configuration writes it, holding the list of
                          the simulated devices of that type
       device            the device this one simulates, naming the
                          entry
       simulate           true for tcs-sim to simulate it, false for the
                          real device: required, here or in its group
       enable             true for it to start enabled, as though its
                          panel's Enable button had been pressed; left out,
                          or false, it starts disabled. In XML,
                          <enable value="true"/>
       protocol           which transport, for a network device
       own_address    the socket the device answers from, if this file
                          cares to say: host:port, as every address is
                          written
       group              the group to take unstated settings from, if any
       ...                any of the settings below

The simulated devices are grouped by type, as a configuration's nodes are:
each entry of ``simulated_devices`` is ``type`` and a type, holding the
devices of that type, each named by ``device``. A group is named by
``group`` and says no type, a device's being the one it is written under. In
XML, ``<simulated_devices>`` holds ``<type name="...">`` elements of
``<device name="...">`` elements, and ``<simulated_device_groups>`` holds
``<group name="...">`` elements. Nothing in the file is in an order that
means anything: the types, the devices of one and the groups may be written
in any order. A file in the shape before this one, each device with
``name:`` and ``type:`` of its own, is refused at the line of its first
entry; ``tools/convert-format.py`` rewrites it, keeping its comments.

**Simulated or real: simulate**

Every device the file names says whether it is simulated, with ``simulate``:
``true`` has tcs-sim simulate it, and ``false`` leaves it to the real
device, for which tcs-sim makes nothing. It is said once -- in the device, or
in the group it names -- and never in both, even where the two would agree: a
device does not override its group's. A device the file does not name is
real too.

.. code-block:: yaml

   simulated_device_groups:
     - group: zone_temps
       packet_interval: 100 ms
       simulate: true          # temp_1, temp_2 and temp_3 are simulated

   simulated_devices:
     - type network:
         - device: heaters_1
           simulate: false     # the real heater
         - device: temp_1
           group: zone_temps

Before it simulates anything, tcs-sim compares each device's ``simulate``
with what is at the device's endpoint, by the same rules tcspecial judges a
device by (see `Simulated, Dummy or Real Devices: simulate <tcspecial.html#simulated-dummy-or-real-devices-simulate>`__), and will
not start on a disagreement: ``simulate: true`` where the configuration
points at real hardware, or ``simulate: false`` where it points at a
simulated or dummy device. A simulated device tcs-sim makes itself, a
pseudo-terminal or a socket, is not there yet, and that is no disagreement;
a dummy device, which the scripts in ``bin/`` make, has to be. A device the
file does not name whose endpoint is a simulated or dummy device all the
same is refused too: tcs-sim controls and shows every simulated device, so
each one is named. A ``network`` or ``device-file`` device is a real device
either way and is not compared: ``simulate: true`` has tcs-sim answer at its
far end, and ``false`` leaves it to whatever is there.

A simulated device and a dummy device test different things: tcs-sim answers
a simulated device itself, while tcspecial opens a dummy device in ``/dev`` as
it would the hardware. `Choosing a simulated or a dummy device: reach
<tcspecial.html#choosing-a-simulated-or-a-dummy-device-reach>`__, in the
tcspecial manual, gives the difference and how a simulator file will choose
between them (not built yet).

**Making the kernel's dummy devices**

A dummy device is made by a kernel module, with root, and lasts until the next
boot. The scripts that make them are tcs-helpers', in the checkout beside
tcspecial's, never installed, and refuse to run on a machine that is not a
virtual machine unless ``--on-this-host`` comes first. From the tcspecial
checkout, ``sudo ../tcs-helpers/bin/mk-kernel-dummies --on-this-host`` makes
those tcspecial's examples use -- a CAN bus, a GPIO chip, an I2C bus and the
uinput device; ``iio``, or ``all``, given after ``--on-this-host``, adds an
IIO sensor where the kernel's ``iio_dummy`` has a buffer -- and ``sudo
../tcs-helpers/bin/rm-kernel-dummies --on-this-host`` takes them away. The
tests make theirs in a virtual machine: "Making the Kernel's Dummy Devices" in
the tcspecial manual says how. The table names, for every kind of device
tcspecial is to be tested against a dummy of, the module that makes it, the
script in tcs-helpers' ``bin/`` that makes it, and where its use is written
down, for making one by hand or of a kind the scripts do not make. tcspecial
reads CAN, GPIO, I2C, IIO and network devices today; the other kinds are
listed for the node types to come.

.. list-table:: The kernel's dummy devices: what makes each, and where its
   use is described
   :header-rows: 1
   :widths: auto

   * - Kind of device
     - Kernel module
     - Made here by
     - How to make and use it
   * - CAN bus
     - ``vcan``; ``vxcan`` for a linked pair
     - ``bin/mkvcan``
     - `The Virtual CAN Driver (vcan)
       <https://docs.kernel.org/networking/can.html#the-virtual-can-driver-vcan>`__;
       ``vxcan`` in `ip-link(8)
       <https://man7.org/linux/man-pages/man8/ip-link.8.html>`__
   * - GPIO chip
     - ``gpio-sim``
     - ``bin/mkgpio``
     - `Configfs GPIO Simulator
       <https://docs.kernel.org/admin-guide/gpio/gpio-sim.html>`__
   * - I2C bus
     - ``i2c-stub``
     - ``bin/mki2c``
     - `i2c-stub <https://docs.kernel.org/i2c/i2c-stub.html>`__
   * - IIO sensor
     - ``iio_dummy``, with ``iio-trig-hrtimer`` for its samples
     - ``bin/mkiio``, where the kernel was built with
       ``CONFIG_IIO_SIMPLE_DUMMY_BUFFER``, which stock distribution kernels
       are not
     - No page of its own: ``bin/mkiio`` shows how, making the sensor
       under ``/sys/kernel/config/iio/devices/dummy``; the driver is
       `iio_simple_dummy.c
       <https://github.com/torvalds/linux/blob/master/drivers/iio/dummy/iio_simple_dummy.c>`__,
       and its trigger is in `Industrial IIO configfs support
       <https://docs.kernel.org/iio/iio_configfs.html>`__
   * - Input device
     - ``uinput``
     - ``bin/mkuinput``
     - `uinput module
       <https://docs.kernel.org/input/uinput.html#uinput-module>`__
   * - Network interface
     - ``veth`` for a linked pair; ``tun`` for one a program answers;
       ``dummy`` for one that drops everything
     - nothing yet
     - `veth(4) <https://man7.org/linux/man-pages/man4/veth.4.html>`__;
       `Universal TUN/TAP device driver
       <https://docs.kernel.org/networking/tuntap.html>`__; ``dummy`` in
       `ip-link(8) <https://man7.org/linux/man-pages/man8/ip-link.8.html>`__
   * - Bluetooth controller
     - ``hci_vhci``
     - nothing yet
     - No page of its own: BlueZ's emulated controller, ``btvirt``, is
       described in its `test-runner
       <https://github.com/bluez/bluez/blob/master/doc/test-runner.rst>`__;
       the driver is `hci_vhci.c
       <https://github.com/torvalds/linux/blob/master/drivers/bluetooth/hci_vhci.c>`__
   * - USB host controller
     - ``vhci-hcd``, through USB/IP
     - nothing yet
     - The kernel's `usbip README
       <https://github.com/torvalds/linux/blob/master/tools/usb/usbip/README>`__,
       which gives the steps to attach a device; the protocol is in `USB/IP
       protocol <https://docs.kernel.org/usb/usbip_protocol.html>`__
   * - Video device
     - ``vivid``
     - nothing yet
     - `The Virtual Video Test Driver (vivid)
       <https://docs.kernel.org/admin-guide/media/vivid.html>`__
   * - PTP clock
     - ``ptp_mock``, a clock other drivers make; ``netdevsim``, the
       kernel's simulated network device, is one (``modinfo netdevsim``
       lists it)
     - nothing yet
     - No page of its own: the driver is `ptp_mock.c
       <https://github.com/torvalds/linux/blob/master/drivers/ptp/ptp_mock.c>`__,
       and clocks in general are in `PTP hardware clock infrastructure for
       Linux <https://docs.kernel.org/driver-api/ptp.html>`__

The kernel has no dummy for a serial line that answers, an SPI bus, an
HDLC line or an RPMsg channel, so those are tested only against tcs-sim's
simulated devices.

Each simulated device has the same panel, whatever simulates it: its
button, which has it take part or not, and what it sent and what reached it.
Where the kernel makes a dummy device, tcs-sim watches it -- the
lines of a ``gpio-sim`` chip, the registers of an ``i2c-stub`` chip -- and
counts what the vehicle does to it. Two things cannot be seen: a read of an
``i2c-stub`` chip, which changes nothing, and the samples an ``iio_dummy``
sensor's kernel trigger makes. A device that is only driven, such as a
heater, sends nothing, counts what the vehicle sends it, and takes no packet
interval. Switched off, a device sends nothing, answers nothing and acts on
nothing -- a heater warms no mass -- and still counts what reaches it.

**What it simulates**

Two things describe the device rather than the simulation, and are required
for that reason. The two files are joined by handler name and by nothing else
-- and a name is what a set copied from another one keeps -- so a simulator
configuration written for one set parses happily against another set's
devices, and the run that follows looks like a device that never sends.
Stating the type here makes that pairing an error instead.

.. code-block:: text

   type                   the type the device is written under, in the
                          tcspecial configuration's own word: network,
                          device-file, serial, i2c, spi, i2c_tmass,
                          spi_tmass, can, iio, rpmsg, gpio or hdlc. Must be
                          the type that configuration
                          writes it under
   protocol               which transport, for a network device, and refused
                          for any other type. Must be what that configuration
                          says
   own_address        the socket the simulated device answers from: for
                          a UDP device the host and the port together,
                          127.0.0.1:7000, as every address is written -- the
                          host alone for any port, 0.0.0.0:7000 for that port
                          on any interface; for a Unix datagram one, a path.
                          Optional, only for those two types, and not for a
                          triggered one, which waits at the address the
                          tcspecial configuration gives

Where the device *is* is not stated here at all: the simulator takes it from
the tcspecial configuration, which decides it. Writing ``device_interface``
here -- or ``address``, which that file spelled it before -- is refused with
the place it belongs; they are the likeliest thing to be carried
across from the other file.

What this file may say about an address is the other end of the same link: the
socket the simulated device answers from.

.. code-block:: yaml

   simulated_devices:
     - type network:
         - device: auto-send
           packet_interval: 1 s
           # The socket this device answers from, not the one the
           # handler waits at.
           own_address: 127.0.0.1:7000
           protocol: udp

Nothing in the link needs it -- a handler learns where its device is from the
first packet it gets -- but something outside the simulation may: a rule on a
firewall, or a capture being read afterwards. Only a datagram device that
is not asked has an address of its own to bind; a stream device, and a
datagram device that is asked, is the end that waits, so it binds the
address the tcspecial configuration gives it. A Unix datagram
device answers from a path, so its address is a path. A file that writes
``own_port`` beside ``own_address``, as one did before the two were
one, is refused and told to write them together;
``tools/convert-format.py`` rewrites it so. Neither end
may be the other: a device told to bind its handler's own socket is refused
rather than left to fail at the bind. Stating neither gets what every
simulator configuration asked for before this existed -- any interface and a
port the system chooses.

A word that is not a setting is refused here too -- in a device, in a group,
and in the file's own sections. A misspelled setting that was ignored would
have the simulator do something other than what the file asked for and say
nothing: a device asked through a misspelling to drop a tenth of its packets
drops none, and looks exactly like one that was never asked.

Neither the type nor the transport is taken from this file: the tcspecial
configuration decides both, and a disagreement about either is an error naming
the device and what each file says of it. A group may carry them, like any
other setting -- though devices that share a rate need not share a transport,
which is why the thermostat's simulator file leaves them with the devices.

**Settings**

.. code-block:: text

   packet_interval        how long between packets, as a length of time --
                          1 s, 500 ms, 0.25 s -- or ``continuous`` for as fast
                          as the device can be driven. Periodic devices
                          only: a triggered one sends when it is asked, and
                          stating an interval for one is an error
   segment_interval       how long between the segments of one packet,
                          likewise, ``continuous`` included; defaults to the
                          packet interval
   polling_interval       how often tcs-sim reads what the kernel says
                          nothing of, as a length of time. The lines of a
                          gpio-sim chip that the vehicle drives: 20 ms unless
                          stated. The registers of a device on i2c-stub: its
                          packet_interval unless stated, or 10 ms for one
                          that sends nothing, such as a switch. tcs-sim is
                          told of everything else it simulates, and a chip
                          simulated as its part, such as an INA226, goes by
                          its packet_interval: stating this for either is an
                          error
   segment_size           bytes in one segment; defaults to the whole packet,
                          whose size the tcspecial configuration gives

**The physical model**

Every simulated device above sends bytes from a random number generator,
which exercises a link and no control loop at all: three sensors sending noise
never agree, so a vote over them says nothing and a thermostat downstream of
it cannot be seen working.

A physical model gives them something to agree about. It is the vehicle's
physical parts -- a zone, the heaters that warm it -- each simulated alone and
joined to the others. Join the sensors to what they measure and the heaters'
switches to the heaters, and what the vehicle reads becomes a consequence of
what the vehicle drove.

The examples' models are small -- a zone and its heaters, a power bus through
an orbit, a lander's engine and the body it brakes -- because each models only
what its example needs. The physical layer is not limited to that. Every
component is simulated alone and joined to the others through its terminals,
so components can be added until the model is the entire vehicle: its power,
its heat, its mass and its motion, each sensor's readings a consequence of
all the rest, and a fault in one part seen where it shows up in another.
The real sensors and actuators that could be simulated next, each the part
its field uses -- cubesats and small undersea vehicles to begin with -- are
catalogued in `Parts to Simulate <simulated-parts.html>`__.

The model is in the simulator file's ``world`` section, beside the simulated
devices joined to it, so that one file says the whole of what tcs-sim simulates
and a device's ``connects`` names a terminal the same file says is there. Two
examples that fly one vehicle share it by sharing the whole simulator file, a
link to it beside each configuration. The world is YAML only: a simulator file
written in XML has none.

.. code-block:: text

   world                  in the simulator file. Optional
     ambient_temp         the temperature every thermal mass's surroundings
                          are about: "288.15 K". Required where there is a
                          thermal_mass
     physical
       components         the components, grouped by type
       connections        how they are joined, each from an output to an
                          input

The model holds the components it is made of, under ``components``, and the
connections between them, under ``connections``, as a configuration holds
nodes and links. The components are grouped by type, as
a configuration's nodes are: each entry of ``components`` is ``type`` and a
type, holding the components of that type, each named by ``component``.
Nothing in the model is in an order that means anything -- not the types,
the components of one, or the connections -- and tcs-sim runs it the same
however it is written: two events due at one moment come in the order of
their components' names, and the outputs an input sums are added in the order
of theirs. The shapes a model had before are refused, each told where it goes
now: a simulator file still naming a model in a file of its own,
``physics: zone-physics.yaml``; such a file given as a simulator file; a
``physics`` or ``physical`` section at the top of a simulator file, not under
``world``; the world's model written as ``physics``, which is what it was
called until 2026-11-23, told to call it ``physical``; a zone stating its own
``environment``, which is the world's ``ambient_temp``; a component with
``name:`` and ``type:`` of its own; and a simulator file still declaring masses
itself.

Where tcs-cfge drew each component is kept last in the simulator file, in a
``tcs-cfge`` section of its own, as a configuration keeps its nodes' places:

.. code-block:: yaml

   tcs-cfge:
     nodes:
       - { node: zone, x: -193, y: 280 }
     pages:
       thermostat-common: [zone]

tcs-sim ignores it. A component it does not name is laid out down tcs-cfge's
Physical pane by name, so the section is never needed, and it is written as
components are moved there. Each component is drawn on the page it was placed
from: one placed on a subdiagram's page is listed under that subdiagram's name
in ``pages``, and one listed nowhere is drawn on the top page. A component
is placed from the physical list
as a node is from its own list: click its type, and it is put down the
pane where the others are, or drag the type onto the Physical pane, and it
is put where it is let go. In tcs-cfge a component is moved, edited, deleted
and joined as a node is: drag it, right click it for Edit and Delete, and
draw a line from its output or input terminal to another component, for a
connection, or to a device, to set that device's ``connects``. A line
drawn the other way, from a device's terminal to a component, sets it too:
from a ``moc`` terminal, what drives the device, it offers the component's
inputs -- a heater's ``on``, a zone's ``heater_1`` -- and from a ``world``
terminal, what it reports, the component's outputs -- a zone's
``temperature``. Where a line could mean more than one terminal -- a
heater's heat, current and heating, to a sensor -- tcs-cfge asks which.

Each component is one simple part, of one of these types:

.. code-block:: text

   heater                 a resistance on a supply, switched on and off
     component            the name connections and devices use
     power                what it gives out while on, at its nominal
                          voltage: "60 W"
     voltage              its supply's nominal voltage: "28 V"
     ripple               how much its supply varies: a standard deviation,
                          as a fraction of nominal, written bare. Optional
     ripple_time          how slowly it varies, as a length of time. With
                          ripple and refused without it, and refused with
                          its supply joined, which says how it varies
     at                   provisional: the thermal_mass its heat goes
                          to, "bus.interior"; joins its heat to the mass's

   thermal_mass           one body at one temperature, in surroundings
                          about the world's ambient_temp
     component            the name connections and devices use
     time_constant        how fast it loses the difference, as a length
                          of time. Left out (experimental and
                          provisional), it loses nothing, and states start
     capacity             how much heat it takes to warm it a kelvin:
                          "20 J/K"
     swing                how far its surroundings swing either side of
                          ambient_temp, as a sine wave: "3 K". Optional
     period               how long one swing takes. With swing and refused
                          without it
     wander               how far its surroundings wander at random: a
                          standard deviation, "0.5 K". Optional
     wander_time          how slowly they wander, as a length of time. With
                          wander and refused without it
     start                where it starts: "292.15 K". Optional; left out,
                          it starts at ambient_temp
     heater_1_power       what its first heater of its own gives while on:
                          "4 W". Wanted where heater_1 is joined
     heater_2_power       and its second's, wanted where heater_2 is

   sun                    sunlight and shadow, through an orbit or a day
     component            the name connections and devices use
     period               how long one orbit takes: "90 min"
     eclipse              how much of it is in shadow, as a fraction,
                          written bare: "0.35"
     start                how far round the orbit it starts, from the start
                          of its sunlight, as a fraction; on a surface,
                          how far through the day from midnight, noon
                          unless stated. Optional
     The rest are experimental and provisional, refused without
     --provisional-physical: see "Experimental and provisional" below
     distance             how far from the Sun: "1.52 AU". Optional; the
                          light is one at 1 AU and less as the square
     body                 the body it orbits or stands on: mercury, venus,
                          earth, moon, mars or jupiter, which gives its
                          distance. With no orbit, never in shadow
     altitude             the orbit's height: "420 km". With beta and body,
                          in place of period and eclipse, which are worked
                          out
     beta                 the angle from the orbit's plane to the Sun:
                          "30 deg"
     latitude             on a body's surface, how far north: "-85 deg".
                          The sun then gives overhead too, the light on a
                          level face
     declination          on a surface, the season: how far north the Sun
                          is overhead at noon, "1.5 deg". Optional
     day                  on a surface, how long a day is, where the
                          body's is not wanted: "24 h". Optional

   solar_array            panels turning light into current
     component            the name connections and devices use
     current              what it gives in full sunlight: "7 A"
     at                   provisional: the thermal_mass it is on, which
                          its power is taken from as it leaves; join the
                          battery's voltage to its supply

   load                   something on the bus that draws a current
     component            the name connections and devices use
     current              what it draws while it is on: "2 A", at
                          voltage where it states one
     voltage              with a law but steady, the voltage it draws
                          current at: "28 V"
     law                  provisional: how its current follows its
                          supply, which is then joined to the battery's
                          voltage: steady, the default; resistive, as the
                          voltage; regulated, its power steady, as the
                          inverse
     at                   provisional: the thermal_mass all it draws
                          becomes heat on; join the battery's voltage to
                          its supply

   bus                    where the sources' currents and the loads' meet
     component            the name connections and devices use

   battery                a store of charge on the bus
     component            the name connections and devices use
     capacity             how much it holds full: "10 Ah"
     empty                its open-circuit voltage empty: "24 V"
     full                 its open-circuit voltage full, more than empty:
                          "33.2 V"
     resistance           its internal resistance: "0.05 ohm"
     charge               how full it starts, as a fraction: "0.6"
     at                   provisional: the thermal_mass its losses go
                          to, "bus.interior"; joins its heat to the mass's

   engine                 a throttled engine and its fuel
     component            the name connections and devices use
     thrust               its thrust at full throttle: "4500 N"
     isp                  its specific impulse, as a length of time:
                          "311 s"
     fuel                 the fuel it starts with: "100 kg"

   body                   a mass falling under gravity, pushed and burning
     component            the name connections and devices use
     mass                 its mass at the start, fuel and all: "1500 kg"
     gravity              the gravity it falls in: "1.62 m/s2"
     altitude             how high it starts: "500 m"
     velocity             how fast it starts, up more than nought:
                          "-20 m/s"

   lander                 a craft flown in two dimensions over a
                          landscape, burning its fuel, landing or
                          crashing, and starting again
     component            the name connections and devices use
     dry_mass             its mass with an empty tank: "6000 kg"
     fuel                 the fuel it starts with: "2000 kg"
     isp                  its thrusters' specific impulse, as a length of
                          time: "311 s"
     thrust_x             its full thrust along X, either way: "12000 N"
     thrust_y             its full thrust along Y, either way: "24000 N"
     gravity              the gravity it falls in, towards negative Y:
                          "1.62 m/s2"
     x, y                 where it starts, the place between its feet:
                          "60 m", "540 m"
     width, height        the display, which is its world: "1000 m",
                          "600 m"
     ground               the ground, points from the left edge to the
                          right, each x,y, then m: "0,200 ... 1000,150 m"
     pad                  two points of the ground, level, then m:
                          "470,90 530,90 m"
     outline              its outline, lines of points about the place
                          between its feet, parted by |, then m
     landing_speed        the fastest down it may touch the pad and land:
                          "3.05 m/s"
     landing_drift        the fastest sideways it may touch the pad and
                          land: "1.22 m/s"
     pause                how long it stays down after a crash before it
                          starts again by itself: "3 s"
     pad_wait             how long it stands on the pad after a landing
                          before it starts again by itself, unless it
                          lifts off first: "10 s", the default
     appearance           how the window draws it, its flight the same
                          either way: lander, the default, or sleigh
     chimney              the height of a chimney as wide as the pad
                          standing on it, whose top is the pad instead,
                          its top no higher than 60% of the display's
                          height: "60 m"; none where it is not stated

   joystick_3_4           a three-armed joystick: two axes set by hand from
                          tcs-sim's window
     component            the name connections, devices and the window
                          use

   The controls and displays, shown in tcs-sim's Controls and displays
   pane (see "The Controls and displays pane" above). Each has a
   component, as the joystick does, and each but the indicator light a
   value_type: boolean, u8, u16, u32, u64, i8, i16, i32, i64, f32 or f64.
   Every value they state is written as a value of that type.

   bar_graph              a display: a bar filled as far as its value goes
     value_type           a number type, not boolean
     min, max             its empty and its full ends, min less than max
     orientation          horizontal, the default, or vertical

   constant               a source of one fixed value, which nobody moves
     value_type           a number type, not boolean
     value                its value

   indicator_light        a display: a lamp lit while its input is true
     on_colour            its lens's colour lit: red, orange, yellow,
                          green (the default), blue, sky_blue, purple or
                          grey; unlit, it is white
     on_label, off_label  the words beside it lit and unlit, one line of
                          at most 16 characters: ON and OFF by default
     show_labels          true, the default, to write those words beside
                          it, or false to leave them out; a screen reader
                          is told them either way

   selector_switch        a control: a knob turned by hand to one of its
                          positions
     value_type           the type of its input and its outputs
     positions            two to twelve, clockwise, each name: off value:
                          { heater_a: false, heater_b: false }
     start                the position it starts at; its first by default

   slider                 a control: a knob slid along a track by hand
     value_type           a number type, not boolean
     min, max             its least and its most, min less than max
     step                 how far a step moves it; the range must be a
                          whole number of steps. By default one for a
                          whole number, a hundredth of the range for a
                          float
     start                where it starts, on a step; min by default
     orientation          horizontal, the default, or vertical

   toggle_switch          a control: a lever thrown on or off by hand
     value_type           the type of its input and its output
     off_value            what its output gives while it is off
     start                on or off, the default

   The next three are experimental and provisional, refused without
   --provisional-physical: see "Experimental and provisional" below.
   They have no terminals: the masses they join are advanced together,
   exactly, as one network.

   structure              the vehicle as a box: six panels and an
                          interior, each a thermal mass, named bus.+x,
                          bus.-x, bus.+y, bus.-y, bus.+z, bus.-z and
                          bus.interior for one called bus, each panel
                          with a face outside, linked to the interior and
                          along each edge; connections name them as they
                          would a thermal_mass: bus.interior.temperature
     component            its name, the first part of its parts' names
     size                 its length along X, Y and Z: "1 m, 1 m, 1.5 m"
     attitude             sun_pointing, +Z at the Sun; nadir_pointing,
                          -Z at the body its sun orbits, +X along its
                          path; inertial, fixed among the stars, +Z
                          square to the orbit, +X towards the Sun's
                          direction in it; cruise, between bodies, +Z
                          square to the Sun, turning about it; landed,
                          on a body's surface, +Z up, +X north, +Y west
     sun                  the sun that lights it: in orbit for
                          nadir_pointing and inertial, between bodies for
                          cruise, with a latitude for landed
     start                where its parts start: "290 K"; the world's
                          ambient_temp unless stated
     spin_period          how long a cruising turn takes: "20 min", the
                          default
     reference            the temperature its faces run near: "290 K", as
                          a surface's
     panel_capacity       what a square metre of panel takes to warm a
                          kelvin: "2700 J/K/m^2", the default
     interior_capacity    what its inside takes, all of it: "90000 J/K"
                          for each cubic metre unless stated
     conductance          what a square metre of panel passes to the
                          inside, a kelvin: "5 W/K/m^2", the default
     edge_conductance     what a metre of edge passes between panels, a
                          kelvin: "1 W/K/m", the default
     +x, -x, +y, -y,      each face's coating, as a surface's; a face
     +z, -z               covered in solar_cells loses their efficiency's
                          share of the sunlight it absorbs, as power
     others               the coating of every face not named:
                          white_paint unless stated

   thermal_link           heat carried between two thermal masses, from
                          the warmer to the cooler: a strap, a bolted joint
     component            its name
     between              the two masses it joins: "box, radiator"
     conductance          what it carries for each kelvin between them:
                          "0.5 W/K"

   surface                one face of the vehicle, on one thermal mass,
                          warmed by the Sun and the body its sun orbits,
                          giving heat off into space
     component            its name
     at                   the thermal mass it is on
     sun                  the sun that lights it; not for facing space
     facing               sun, square to the Sun; level, up, on a body's
                          surface (a sun stating latitude); nadir, down at
                          the body its sun orbits (a sun stating body,
                          altitude and beta); or space, a radiator
     area                 its area: "0.5 m^2"
     coating              white_paint, black_paint, radiator, mli,
                          solar_cells or bare_aluminium; or state both of:
     absorptivity         the fraction of sunlight it absorbs: "0.2"
     emissivity           the fraction of a black body's heat it gives off:
                          "0.85"
     reference            the temperature it runs near: "300 K", 293.15 K
                          unless stated. Its loss to space is a straight
                          line touching the true curve there, so it is
                          understated away from it and the mass runs warm;
                          the log says so once where the mass runs more
                          than 30 K from it
     view_factor          facing nadir, the fraction of its sky the body
                          fills: "0.6". Optional; worked out from the
                          orbit's altitude unless stated

Every figure is written with its unit, and one without it, or in another
unit, is refused, saying what to write: a bare ``60`` could be watts or
kelvin a second. A fraction, which has no unit, is written bare. A
``thermal_zone``, which is what a ``thermal_mass`` was called before, is
refused, told the name it has now.

Each type has fixed terminals, the places it is joined at, each an input or an
output, carrying a value in one unit, a decision, or records:

.. code-block:: text

   heater         on            in    a decision: whether it is on
                  heat          out   W, nought while off
                  current       out   A, nought while off
                  supply        in    V, provisional: the battery's
                                      voltage, in place of its nominal
                                      one; its heat goes as its square
   thermal_mass   heat          in    W, the sum of everything joined to it
                  temperature   out   K
                  heater_1      in    a decision: its first heater of its
                                      own, adding heater_1_power while on
                  heater_2      in    a decision: its second, adding
                                      heater_2_power while on
   sun            light         out   a ratio: one lit, nought in shadow
   solar_array    light         in    a ratio
                  current       out   A, its full-sun current times light
                  supply        in    V, the battery's voltage, for heat
                  heat          out   W, less than nought: the power it
                                      gives out, current times supply
   load           shed          in    a decision: shed while asserted, and
                                      never shed where nothing is joined
                  current       out   A, nought while shed, by its law
                  supply        in    V, the battery's voltage, for heat
                                      and for its law
                  heat          out   W, current times supply
   bus            supply        in    A, the sum of the sources joined to it
                  demand        in    A, the sum of the loads joined to it
                  current       out   A, supply less demand
   battery        offered       in    A, what the bus has left over
                  voltage       out   V
                  current       out   A, what flows in: nought into a full
                                      battery, whose charge is shunted
                  charge        out   a ratio, the fraction it holds
                  heat          out   W, what its resistance loses
   engine         throttle      in    a ratio, held within nought and one
                  force         out   N, nothing once its fuel is gone
                  flow          out   kg/s, the fuel it burns
   body           force         in    N, the sum of the forces on it
                  flow          in    kg/s, the sum of the mass it loses
                  altitude      out   m
                  velocity      out   m/s, up more than nought
                  contact       out   a decision: asserted on the ground
   lander         throttle_x    in    a ratio, held within minus one and one
                  throttle_y    in    a ratio, held within nought and one:
                                      up only, from the engine on its
                                      bottom, which once lit burns at no
                                      less than a tenth
                  x, y          out   m, the place between its feet
                  velocity_x    out   m/s
                  velocity_y    out   m/s, up more than nought
                  fuel          out   a ratio, the fraction of a full tank
                  landed        out   a decision: asserted while it stands
                                      on the pad, having landed
                  crashed       out   a decision: asserted from a crash
                                      until it starts again
                  acceleration_x out  m/s2, its thrust over its mass
                  acceleration_y out  m/s2, its thrust over its mass and
                                      gravity, up more than nought
                  restart       in    a whole number: each new one other
                                      than nought starts it again at once
                  sky           out   records: its stars, sent down
                  sky_quench    in    a whole number: while it is the
                                      sky's generation, the sky is not
                                      sent
                  rating        in    a ratio: a landing's rating, as
                                      tcs-sim's window shows it
                  rating_autoland in  a decision: whether Autoland helped
                                      fly that landing
                  rated         in    a whole number: each new one other
                                      than nought takes rating and
                                      rating_autoland, stamped with the
                                      time, into its ratings
                  ratings       out   records: its latest 20 ratings,
                                      the latest first, sent down
   joystick_3_4   set_x         in    a ratio, driven by tcs-sim's window
                  set_y         in    a ratio, driven by tcs-sim's window
                  x, y          out   a ratio each, held within minus one
                                      and one
   bar_graph      moc-in        in    its value_type; must be joined
   constant       moc-out       out   its value_type: its value
                  world-out     out   the same
   indicator_light moc-in       in    a boolean; must be joined
   selector_switch moc-in       in    its value_type; must be joined
                  (each position's name)
                                out   its value_type: moc-in while it is
                                      chosen, its off value otherwise
   slider         world-out     out   its value_type: where it is set
   toggle_switch  moc-in        in    its value_type; must be joined
                  world-out     out   moc-in while it is on, off_value
                                      while it is off

The controls' and displays' terminals are on two sides: what the vehicle or a
constant sends comes in on the moc side, and what a simulated sensor reads
goes out on the world side. A connection joins an output to an input on the
same side, and carrying the same type.

A terminal is written as the component's name and its own, joined by a dot:
``zone.temperature``. A connection goes from an output to an input of the
same kind, and one joining two outputs, two inputs, or a value in one unit to
an input in another, is refused, naming both. An input takes one output, or
the sum of every output joined to it where its type says so, as a zone's
``heat`` does.

A heater's heat goes as the square of its supply voltage, and its current as
the voltage. A battery's charge moves in a straight line with its current,
and its voltage runs straight from ``empty`` to ``full`` with its charge, plus
what its resistance drops; full, a charging current is shunted, and empty, it
is held there with its voltage below ``empty`` showing it. The sun is lit or
dark, changing all at once twice an orbit. An engine's thrust is its throttle
times its full thrust, and it burns that over its specific impulse in fuel
until there is none, when it stops. A body falls by the rocket equation with
gravity, which has a closed form while its force and its flow are held, and is
set down when it reaches the ground, a moment found ahead of time and met
exactly; it stays down until a force beating its weight lifts it. A zone
cools towards its surroundings with its time constant and
is warmed by the heat joined to it, its capacity turning watts into kelvin a
second; with a fifty second constant, twenty joules a kelvin and a hundred
and twenty watts, it would settle three hundred kelvin above its
surroundings. It starts at the world's ambient temperature with the heaters off, because a
vehicle coming up cold is the case a thermostat exists for, unless it states
``start``, and then there.

A lander is flown along each axis by its throttle times that axis's full
thrust, positive towards positive X, to the right, or positive Y, up, and
burns ``(|Fx| + |Fy|) / (isp * 9.80665)`` of fuel a second, so that its mass,
its dry mass and the fuel left, falls as it flies and the same push
accelerates it more as the tank empties; each axis is the rocket equation a
body falls by, with gravity on Y alone, until the tank is dry. Its landscape is
held to rules as it is read: the ground runs from the left edge to the right,
each point further right than the last, no steeper than 70 degrees and no
higher than 60% of the height; the pad is two of its points, level, at
least as wide as the lander, its middle within the middle half of the width and no
higher than a fifth of the height; and the lander starts wholly within the
display. The moment any of its outline first meets the ground is found ahead
of time, by looking along its path; it has landed if all of it is over the
pad, it meets nothing but the pad, and it is going no faster than
``landing_speed`` down and ``landing_drift`` sideways, and has crashed
otherwise. Leaving the display is not coming down: it flies on out of
sight, and has crashed only if it drops below the display's bottom line,
which goes on indefinitely to either side. Landed, it stands still on
the pad, burning fuel as its throttles say, until thrust up greater than
its weight lifts it off and it flies on, or, once it has stood there
for ``pad_wait``, it starts again. Crashed, it stays still for
``pause``, or until it is restarted; then it starts again where it
started, with a full tank. A
joystick gives out what tcs-sim's window sets it to, each axis held within
minus one and one.

A simulated device is joined to one terminal by a setting of its own, which
like every other setting may be stated on a group instead -- or, for a
chip, to one for each thing it measures, as below:

.. code-block:: text

   connects               the terminal it is joined to: zone.temperature,
                          heater_1.on. Joined to an output, it reports it;
                          joined to an input, it drives it. A GPIO device
                          that watches lines names a decision for each line,
                          in the order of its lines: heater_1.heating,
                          heater_2.heating
   offset                 how far the place a sensor is on sits from
                          what its terminal says, in the terminal's
                          unit: "+0.2 K". Optional

A sensor joined to an output reports a value in the encoding of the conversion
its readings go to, and a decision -- a lander's contact with the ground -- as
the text ``1`` or ``0``: at once when it changes, waiting on the model for the
moment rather than for its next turn, and again every packet interval. A
sensor joined to records -- a lander's ``sky`` -- sends four whole records
a packet, never one split between two, every packet interval, round and
round, and nothing while they are quenched: a lander's sky's records are each
16 bytes, laid out as tcsprotocol's ``node::physical::lander`` says. An
actuator joined to an input drives it with what the vehicle sends: a whole
number -- a set of lines, or a thermostat's decision as the ``u8`` a switch
takes, a thermal mass's heater being on where it is not nought -- or a value,
four bytes of its unit's steps, which has to come
from a node sending that unit -- an engine's throttle from a ``process``
answering a ``ratio``. An input is driven by one actuator, and not by one and a
connection too: two would each switch it over the other. A heater's ``on`` that
nothing drives is refused, being a part nothing can switch, and so is a
component nothing is joined to, which is most likely a misspelled ``connects``.
A GPIO device that watches lines is pulled rather than signalled: each of its
lines is held high while its terminal's decision is on, and moved as that
changes -- a line sensing a heater, pulled to the heater's ``heating``,
which is on only while the heater is really heating, so a heater disabled in
tcs-sim reads low whatever it is told. One terminal for each line is required,
and a list of terminals anywhere else is refused. The settings that joined a
device to a thermal mass -- ``reads``, ``heats``, ``output``, ``input``,
``rate`` -- are refused, told what says it now.

A sensor sends the bytes the conversion its readings go to -- ``to_kelvin``
or ``to_value`` -- will read back as what it reports. The format, the scale
and the offset are taken from that node, not stated here -- a scale written
in two files is a scale that can disagree with itself -- so a sensor whose
readings reach no conversion, or two, or one in another unit than its
terminal, is refused.

A simulated heater sends nothing: being driven is the whole of what it is
for. It acts on what the vehicle decided as it arrives, whatever its packet
interval, so how far the zone overshoots is up to the sample interval alone:
the vehicle cannot see the band crossed until its next sample, and the
heaters heat until then.

A simulated heater has to be a device the simulator can be driven through:
a socket, or a set of discrete lines, which tcs-sim watches as the vehicle
drives them.

**A chip, simulated as its part.** An ``i2c`` device whose node reads
registers -- it gives ``reads``, as "Reading a chip register by register"
in the tcspecial manual says -- is simulated as the part it is under, and
answers as that part does, register by register, through the kernel's
``i2c-stub``. tcs-sim has a model of one part so far, TI's INA226; a
register-mapped device under any other is refused, told which parts it
can simulate. A chip measures more than one thing, so its ``connects``
names a terminal for each, as a mapping, and it gives the board's
settings the part needs:

.. code-block:: text

   connects               a terminal for each thing the part measures:
                          an INA226's { bus_voltage: battery.voltage,
                          current: camera.current }, in volts and amperes
   shunt                  an INA226's shunt resistance: "2 mohm" or
                          "0.002 ohm". Required of an INA226, and refused
                          of every other device

To simulate an INA226 watching a camera's supply:

1. Load the stub with a chip at the INA226's address, which needs root,
   and note the bus it prints:

   .. code-block:: console

      $ ../tcs-helpers/bin/mki2c --on-this-host 0x40

2. In the configuration, put the device under ``manufacturer ti`` and
   ``part ina226``, at that address, with its ``setup`` and ``reads``.
3. In the simulator file, put its entry under the same maker and part,
   and join it to the physical model:

   .. code-block:: yaml

      simulated_devices:
        - type i2c:
            - manufacturer ti:
                - part ina226:
                    - device: eps_monitor
                      simulate: true
                      packet_interval: 100 ms
                      connects:
                        bus_voltage: battery.voltage
                        current: camera.current
                      shunt: "2 mohm"

   In XML, ``connects`` holds an element for each measurement:
   ``<connects><bus_voltage>battery.voltage</bus_voltage>...</connects>``.
4. Check the two files together:

   .. code-block:: console

      $ tcs-verify eps.ytcs eps-sim.yaml

   A measurement the part does not make, one left unjoined, a terminal in
   another unit, or a missing ``shunt`` is named. Nothing printed means
   they are right.
5. Run tcs-sim. Every packet interval it reads back the registers the
   vehicle may write -- configuration, calibration, mask/enable and alert
   limit -- and applies any that changed, works the chip's results out of
   the terminals by the datasheet's arithmetic, and writes every register
   into the stub, putting back any read-only one the vehicle wrote. A
   write is late by at most one packet interval. The chip starts as the
   part powers on, its calibration nought, so it reads no current until
   the vehicle's ``setup`` writes one. Its panel counts each write it saw
   as a packet received.

What the stub cannot show is said when the chip starts: it records no
reads, so the INA226's conversion-ready flag stays set from one conversion
to the next rather than clearing when read, and a triggered mode converts
once when it is chosen. The alert pin is not modelled.

**A joystick, played on an event device.** An ``evdev`` device with no
``sim_address`` is played on an event device tcs-sim makes through the
kernel's ``uinput``. Its ``connects`` joins each axis, by its Linux name,
to a terminal from minus one to one, such as a joystick's, as a mapping;
one axis may name its terminal alone:

.. code-block:: text

   connects               a terminal for each axis the node reads:
                          { ABS_X: joystick_3_4.x, ABS_Y: joystick_3_4.y },
                          each a ratio, scaled to the axis's range

To play a joystick for a tcspecial that reads one:

1. Let yourself make event devices, which needs root, once after each
   boot:

   .. code-block:: console

      $ sudo ../tcs-helpers/bin/mkuinput --on-this-host

2. In the configuration, give the ``evdev`` node a ``path`` tcs-sim may
   make, such as ``/tmp/tcs-stick``, and no ``sim_address``.
3. In the simulator file, put a joystick in the physical model and join
   the device's axes to it:

   .. code-block:: yaml

      simulated_devices:
        - type evdev:
            - manufacturer unknown:
                - part unk-1:
                    - device: stick
                      simulate: true
                      packet_interval: 50 ms
                      connects:
                        ABS_X: joystick_3_4.x
                        ABS_Y: joystick_3_4.y

4. Check the two files together:

   .. code-block:: console

      $ tcs-verify stick.ytcs stick-sim.yaml

   An axis the node does not read, one left unjoined, a terminal that is
   not a ratio, or axes joined to two components is named.
5. Run tcs-sim. As the device starts it makes the event device, named
   ``tcs-sim joystick_3_4``, makes ``/tmp/tcs-stick`` a link to it, and
   sets the axes every packet interval to where the joystick stands; the
   link is taken away as it stops. Two tcspecials reading one joystick
   read one event device, so give an axis both read the same range in
   both configurations: tcs-sim refuses two that differ, naming both. With
   no ``connects``, each axis moves to a random value in its range.

**A device that needs power, or a temperature it works in.** A simulated
device, joined to the model or not, may say what it needs of it to work,
and is silent while it does not have it, as a part browned out or too hot
or cold answers nothing. These are experimental and provisional, refused
without ``--provisional-physical``:

.. code-block:: text

   powered_by             the voltage it runs from: battery.voltage
   min_voltage            the least it runs on: "22 V". With powered_by,
                          and refused without it
   at                     the thermal_mass it is on: bus.interior
   min_temp, max_temp     the range it works in, either or both:
                          "233.15 K", "358.15 K". With at, and at with
                          neither is refused

Each packet interval the device looks at the model. Off, it sends nothing
and keeps its link open, as ``silent_after`` does; a stream, TCP or Unix,
also hangs up, and takes no connection until it is back on. Back on, it
starts again as it started the run: its counted faults, ``silent_after``
and ``close_after``, count from there. A group may state any of these for
its devices, as it does every other setting.

A simulator file with a model, and its devices joined to it:

.. code-block:: yaml

   world:
     ambient_temp: "283.15 K"         # ten kelvin below the setpoint
     physical:
       components:
         - type heater:
             - component: heater_1
               power: "60 W"          # three kelvin a second on the zone
               voltage: "28 V"
             - component: heater_2
               power: "60 W"
               voltage: "28 V"
         - type thermal_mass:
             - component: zone
               capacity: "20 J/K"
               time_constant: "50 s"  # a fifth of a kelvin a second at it
       connections:
         - { from: heater_1.heat, to: zone.heat }
         - { from: heater_2.heat, to: zone.heat }

   simulated_device_groups:
     - group: zone_temps
       connects: zone.temperature
       packet_interval: 100 ms

   simulated_devices:
     - type network:
         - device: heaters_1
           connects: heater_1.on
           packet_interval: 20 ms   # unused: it hears as it is told
           protocol: udp
         - device: heaters_2
           connects: heater_2.on
           packet_interval: 20 ms
           protocol: udp
         - { device: temp_1, group: zone_temps, protocol: udp }
         - { device: temp_2, group: zone_temps, offset: "+0.2 K",
             protocol: udp }
         - { device: temp_3, group: zone_temps, offset: "-0.3 K",
             protocol: udp }

**How the world moves**

tcs-sim makes one world of the model, which every simulated device joined to it
shares, and nothing ticks: the world is brought up to a moment only when a
simulated device reads or drives it, and a world nobody asks about costs
nothing. Between two moments each component is advanced by its closed form, so
what a sensor reads does not depend on how often it is read. Where a
component's behaviour would change inside an interval -- a battery reaching
full, the sun going into shadow, a lander reaching the ground -- it foresees
the moment as an event, and the world stops there, lets it happen, and goes on,
the events waiting in order of when they fall. Simulated time keeps pace with
the wall clock, which the vehicle runs on, from when the run begins: the first
time a running simulated device asks the world anything. Until then the world
waits, so a lander is still where it starts when its radar is enabled.

**Physically realistic noise**

A simulated sensor reports the zone exactly, and three of them agree to the
count, which real ones never do. Real readings go wrong in two places, and
the difference matters to a loop: what goes wrong at a sensor is that
sensor's alone, and a vote over three can outvote it; what goes wrong in the
zone every sensor sees, and no vote removes it. Each of these is a datasheet
or mission figure, and each is off unless it is stated.

At a sensor, as its own settings or its group's, each in
the unit of the terminal it reports:

.. code-block:: text

   noise                  the random error on each reading: a standard
                          deviation, "0.03 K"
   accuracy               the most its calibration is off by, "0.5 K". A
                          fixed error is drawn once a run, normally
                          distributed with a third of this as its standard
                          deviation and never past it
   drift                  how far its error wanders, slowly: a standard
                          deviation, "0.05 K"
   drift_time             how slowly it wanders, as a length of time. With
                          drift and refused without it
   lag                    its own time constant, as a length of time: a
                          sensor is a small body of its own and follows the
                          one it is on that far behind

A sensor's errors are refused on a simulated actuator. At a heater,
its ``ripple`` and ``ripple_time``; in the zone, its ``swing``, ``period``,
``wander`` and ``wander_time``: what the world does is the model's, and what a
simulated sensor gets wrong is the simulator file's.

Everything that wanders -- a sensor's drift, the environment, a supply -- is
an Ornstein-Uhlenbeck process: a departure drawn back towards nought, whose
size is its standard deviation once settled and whose time is how long it
remembers. Each is stepped by its exact transition, so how much it wanders
does not depend on how often anything reads it, and each starts where a
settled one would be. The swing is part of the zone's equation, which still
has a closed form, so it is as exact as the rest. A lag follows the body's
temperature as if it changed at a steady rate between two readings.

The random draws come from a generator for each component and each sensor,
seeded from the run's seed and its name, so a run with the same seed varies
the same way. The seed is a setting of the ``tcs-sim`` section; without one,
tcs-sim chooses its own and does not say which, so a run worth repeating
states one:

.. code-block:: yaml

   tcs-sim:
     ready: "127.0.0.4:7907"
     seed: 12345

The thermostat example states all of these, with figures of the kind a
datasheet and a low orbit give: two sensors of one part accurate to half a
kelvin, with three hundredths of noise and four seconds of lag, and a better
one; an environment swinging half a kelvin over ninety minutes and
wandering a quarter of a kelvin; a start inside the band; places a fifth and three tenths of a kelvin off the middle;
and supplies varying by two percent.

**Simulating the thermostat**

tcs-sim can simulate thermostat nodes as well, so that the loop closes
in the simulator alone, with no tcspecial running. Name the node in the
``tcs-sim`` section -- or several, separated by commas, for a vehicle with a
thermostat for each of several zones:

.. code-block:: yaml

   tcs-sim:
     ready: "127.0.0.4:7907"
     thermostat: thermostat

tcs-sim then takes each node's ``setpoint`` and ``half_band`` from the
tcspecial configuration, and simulates each alone. Its sensors are the
simulated devices reporting the world whose data reaches the node, and its
heaters the simulated devices driving it that data from the node reaches. A
name left blank between commas, or written twice, is refused, and so are two
nodes that switch one heater, which would each undo the other. Each reads
each sensor's bytes as they leave the simulated sensor -- a dropped reading
never
arrives, and a truncated or corrupted one arrives as the vehicle would see
it -- as the conversion the sensor feeds reads them, and decides on the
median of each sensor's latest reading: more than the half band over the
setpoint, off; more than it under, on; between the two, what it last
decided. The decision is asserted to each of its heaters on every reading,
as the node does aboard.

Never name a thermostat with tcspecial running: its own thermostat switches
the same heaters, and the two would fight.

.. _fault injection:

**Fault injection**

A device that always works exercises only the path where everything works.
These settings have a simulated device misbehave on purpose, so that a
handler's counting, framing, timeouts and reconnection can be made to happen
rather than waited for. Each defaults to no fault, so a file that mentions
none asks for a device that works -- which is what every simulator
configuration written before these existed asks for.

.. code-block:: text

   drop_percent           packets in a hundred that are never sent. A dropped
                          packet is not counted as sent either, which is what
                          tells it from one lost on the way
   corrupt_percent        packets in a hundred with one byte altered. Never
                          left as it was: a corruption that changed nothing
                          would be a fault that did not happen
   truncate_percent       packets in a hundred sent short. Always shorter than
                          the packet size and never empty; a packet of one
                          byte cannot be shortened and goes whole
   jitter                 how late a packet may be, as a length of time,
                          chosen afresh for each one. Waited out inside the
                          interval rather than added to it, so the rate is
                          unchanged and the packet arrives late within it. A
                          length of time and nothing else: leave it out for
                          no jitter
   silent_after           packets after which the device sends no more,
                          leaving its link open; 0 is never. What a wedged
                          instrument looks like from the handler's end
   close_after            packets after which the device hangs up and then
                          listens again, so the handler has to reconnect;
                          0 is never. Streams only -- tcp and unix_stream
   ignore_trigger_percent requests in a hundred a triggered device leaves
                          unanswered, which is what a handler's response
                          timeout exists for. Triggered devices only

The percentages are nought to a hundred; a larger number is an error naming
the setting and the value. A fault the device could not have is an error too:
``close_after`` for anything but a stream, and ``ignore_trigger_percent`` for a
device that sends on its own. Faults belong in this file alone -- the
tcspecial configuration describes what a device is meant to do, and tcspecial
reads it. A device that starts with any fault set says so in one line of log,
so a run is not left to be guessed at afterwards.

.. code-block:: yaml

   simulated_devices:
     - type network:
         - device: auto-send
           drop_percent: 10        # one packet in ten never arrives
           jitter: 50 ms           # and the rest are up to 50 ms late
           packet_interval: 500 ms
           protocol: udp

**Bit errors on the link to the ground: gateway**

The devices' faults are tcs-sim's; the link between tcspecial and the
ground is tcspecial's, and so are its faults. The ``gateway`` section asks
for bit errors on it: each packet up or down -- a command, an answer, a
beacon, the gateway's data either way -- is lost whole with the chance that
at least one of its bits flips.

.. code-block:: text

   gateway                         optional
     bit_error_rate       flips per bit, from 0 to 1, such as 1e-6. Left
                          out, or blank, for no bit errors
     seed                 where the random numbers start: left out, or
                          blank, for the default, 1; a whole number for that
                          number, to lose again the packets a run lost; or
                          random, for one drawn from the clock

.. code-block:: yaml

   gateway:
     bit_error_rate: 1e-5    # a 100-byte packet lost about one time in 125
     seed: random

tcs-sim reads the section and does nothing with it, and neither does
tcspecial: the ground loses the packets -- tcs-moc and lander-station in
their own links, and ``tcs-relay`` between Yamcs and the vehicle for the
Yamcs examples -- and says the rate and the seed as it starts, so a run
with a random one can be had again. It is the ground's simulation, refused
under ``simulate: none``. See `A lossy link to the ground
<tcspecial.html#a-lossy-link-to-the-ground>`__ in the tcspecial manual.

The two files are joined by name. Every data handler needs a simulated device
naming it, and a name here that no handler has is an error rather than a line
with no effect, because a typo is otherwise indistinguishable from a device
meant to be left out.

Several configurations can share one simulator file, and so one world: two
tcspecials on one vehicle, say, each flying its own configuration and both
reading one physical model. tcs-sim is then given every configuration and
the file, which is beside none of them, so it is named, with
``--simulator=FILE`` or ``DEVICE_SIM_YAML``:

.. code-block:: console

   $ tcs-sim --simulator=lander-sim.yaml \
       lander-a.ytcs lander-b.ytcs

The command line
----------------

``tcs-sim --help`` lists its options and what each does. An option it does
not take is refused by name, with the line saying how it is run.

Started by a harness
--------------------

What tcs-sim finds as it starts -- problems in the files, and the warning
about experimental and provisional parts -- it shows in a window, and waits
for the window to be closed. A harness that shows them itself, as tcs-moc
does, gives ``--no-startup-window``: tcs-sim then prints them on stderr
alone, goes on past a warning, and stops at once at an error.

.. code-block:: console

   $ tcs-sim --no-startup-window thermostat.ytcs

tcs-moc gives it to the tcs-sim it starts, and says what that tcs-sim
printed if it stops before it is ready.

Experimental and provisional
----------------------------

Some of the physical model is experimental and provisional: what "The
vehicle in its surroundings" in the `tcs-sim design
<tcs-sim-design.html>`__ describes, which may change or become
unsupported. A simulator file that uses any of it is refused, each use named,
unless tcs-sim is given ``--provisional-physical``:

.. code-block:: console

   $ tcs-sim --provisional-physical orbit.ytcs

Giving it says you have read that section. tcs-verify, tcs-cfge and tcs-moc
take the same flag, and tcs-moc passes it to the tcs-sim it starts; with it,
tcs-verify warns once of the parts the file uses. Feedback on them is
wanted, at https://github.com/vomlehn/tcspecial/issues.

Each device the file names is a device of exactly one of the
configurations, so the configurations name their devices apart: a name
that is a device of two of them, or of none, is refused. One window shows
every configuration's devices, and ``--wait`` waits for a simulator given
the same files in the same order.

Each device says whose it is with ``configuration``, the configuration
file's name without its extension:

.. code-block:: yaml

   - device: thruster_x
     configuration: lander-a
     connects: lander.throttle_x

A tool reading the file with one configuration -- tcs-verify, tcs-moc, the
configuration editor, or tcs-sim given that configuration alone -- takes
that configuration's devices and those naming none, and leaves the others'
alone, so that they are not taken for devices it lacks. With several
configurations, a device's ``configuration`` must be the one it is a
device of. The shipped ``examples/lander-common/lander-sim.yaml``, shared
by ``lander-a`` and ``lander-b``, is written this way. A file used by one
configuration, or by several with the same devices, as the thermostat's
below is, needs none.

A simulated triggered device sends one packet for each request it is sent and
nothing otherwise. The segment settings still apply to it -- how a device
divides an answer is its own business however it was prompted -- but the packet
interval does not, and is refused. Two types cannot be asked at all and are
refused outright: a device file, which tcspecial opens and reads directly,
and a device on a bus, where the master's own read is the request and a
second master cannot see it.

This is the shipped ``examples/thermostat/thermostat-sim.yaml``, a link to
``examples/thermostat-common/thermostat-sim.yaml``, which the thermostat
example shares with thermostat-yamcs, its world shortened here:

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
               start: "292.15 K"
               time_constant: "50 s"

   simulated_device_groups:
     - group: zone_temps
       connects: zone.temperature
       drift: 0.05 K
       drift_time: 30 min
       packet_interval: 1 s
       simulate: true

   simulated_devices:
     - type gpio_inout:
         - manufacturer unknown:
             - part unk-1:
                 - device: gpio-out-tmass1
                   connects: zone.heater_1
                   simulate: true
             - part unk-2:

                 - device: gpio-out-tmass2
                   connects: zone.heater_2
                   simulate: true

     - type i2c_tmass:
         - manufacturer unknown:
             - part unk-3:
                 - device: temp_1
                   accuracy: 0.5 K
                   group: zone_temps
                   lag: 4 s
                   noise: 0.03 K
             - part unk-4:

                 - device: temp_2
                   accuracy: 0.5 K
                   group: zone_temps
                   lag: 4 s
                   noise: 0.03 K
                   offset: +0.2 K

     - type spi_tmass:
         - manufacturer unknown:
             - part unk-5:
                 - device: temp_3
                   accuracy: 0.25 K
                   group: zone_temps
                   lag: 6 s
                   noise: 0.02 K
                   offset: -0.3 K

See Also
========

`TCS Design and Documentation <manual.html>`__
    Every TCS manual and design document, divided by the category of
    TCS software each is about.

`The tcspecial manual <tcspecial.html>`__
    The flight software, its configuration files, the examples, installing and
    running the programs.

`The tcs-moc manual <tcs-moc.html>`__
    The simulated operations center, which starts tcs-sim and shows what it
    simulates.

`The tcs-cfge manual <tcs-cfge.html>`__
    The editor, which draws and edits a simulator configuration's components.

`The TCSpecial design <design.html>`__
    How TCSpecial works inside, and why.

