=========================
The Lander Example Design
=========================

.. contents:: Table of Contents
   :depth: 4
   :local:

.. note::

   The lander example is built as described here. It was written as a plan
   first, and made in the stages of "How it was made", each checked before
   the next; how to run it is in the tcspecial manual's "The lander
   example" and in ``examples/README.md``.

What it is
==========

A lunar landing in two dimensions, flown by hand. tcs-sim draws the lunar
landscape and the lander over it, and below them a joystick; whoever runs
the example flies the lander down onto a landing pad with the joystick,
against the Moon's gravity and with fuel that runs out.

Two tcspecials fly it, called A and B: A has the X axis and B the Y axis.
Each reads its axis of the joystick and drives its axis's thrust, and
sends its axis's position, velocity and acceleration, and the joystick's
value, to the ground. On the ground, Yamcs takes both, and a window of the
example's own, reading Yamcs, draws the landscape and the lander again,
smaller, with a joystick that only shows what was sent. Everything between
the vehicles and Yamcs, both ways, takes as long as it would between the
Moon and the Earth.

The scene
=========

The display
-----------

The display is the world: 1000 m wide and 600 m high, with X increasing to
the right and Y upward. tcs-sim's window and the ground's both draw it
whole, the ground's smaller.

The landing pad
---------------

The pad is a level line twice as wide as the lander, 90 m, as the shipped
simulator file states it; the ground station makes each run's pad as wide
as the shipped file's, and the lander's physical model takes any pad at
least as wide as the lander. Its centre is
within the middle 50% of the display's width, and its height within the
lowest 20% of the display's height. It is drawn as a level line with a
short upright mark at each end, so that it is told from the terrain by its
shape and not by its colour alone.

The terrain
-----------

The terrain is a connected set of straight lines from the left edge of the
display to the pad's left end, and from the pad's right end to the right
edge. Each line goes from left to right, so none overlaps another, and its
slope is no steeper than 70 degrees either way. No point of it is below the
bottom of the display or higher than 60% of the display's height. Below the
lines, the display is filled 50% grey with a little brown, ``#857a6c``.

The landscape is made at random for each run, from a seed. The ground
station takes the seed as ``--seed N``, or chooses one, which it writes at
the head of that run's copy of the simulator file and nowhere else, so
that any landscape can be had again. It makes the pad and the terrain from
the seed, keeping every rule above, and writes them into that run's copy of
the simulator file, which tcs-sim and the ground's window both read: the
landscape is made in one place, and the two draw the same one. The
vehicles do not need it.

The lander
----------

The lander is a simple figure of a lunar lander, drawn for this example
and copied from no other: a body on two splayed legs with feet, about a
thirteenth of the display's height, 45 m, and about as wide as it is tall;
its outline is what meets the ground. It starts at the
upper left of the display, wholly in view.

Flying it
=========

The joystick
------------

The joystick, in tcs-sim's window beside the X and Y values, is a T: a
square, the neutral part, with a rectangle joined to its left, its right
and its top. The lander's engine is on its bottom, pushing it up, and
nothing on its top pushes it down, so there is no rectangle below the
square. A press in the square, dragged out of it, moves the axes; each
axis reads on its own, from the pointer's place along it, so a drag
outward on a diagonal moves both.

* X is 0 at the square's left side and falls linearly to -100 at the left
  end of the left rectangle; it stays at -100 further left, and comes back
  to 0 the same way when the pointer comes back. At the square's right side
  it rises in the same way to 100 at the right end of the right rectangle.
* Y is 0 at the square's top and rises linearly to 100 at the top of the
  upper rectangle, held there beyond it; below the square it stays 0.

The square is the joystick's dead zone. The rectangles, as thick as the
square, are hatched along their outsides a tenth of their travel apart. At
rest a plus is drawn across the square. While the button is held two lines
track the pointer instead: a vertical one across the left and right
rectangles, from the left end of the left one to the right end of the
right one, and a horizontal one across the top rectangle, from halfway up
the square to the rectangle's far end. When the button is let go, the plus
comes back, and both axes read 0 until the next press in the square is
dragged out of it.

Thrust, mass and fuel
---------------------

Each axis's value, from -100 to 100, is a thrust along that axis, positive
values pushing the lander towards positive X or Y and negative values
towards negative X or Y. The vehicle reads the value as a ratio, from -1
to 1, and drives the lander's throttle on that axis with it:

.. code-block:: text

   F = throttle * (full thrust on that axis)

where each axis's full thrust is a setting, chosen as the acceleration a
full push is to give with a full tank, times the full mass. The lander's mass
is its dry mass and the fuel left, so the same push accelerates it more as
the fuel burns. The fuel flows as

.. code-block:: text

   flow = (|Fx| + |Fy|) / (Isp * g0)

with the tank holding about 60 seconds of full thrust on one axis. When it
is empty, there is no thrust. Gravity is the Moon's, 1.62 m/s\ :sup:`2`,
in the direction of negative Y, on the whole of the lander's mass.

Touchdown
---------

The lander touches down the moment any part of its outline first meets a
line of the terrain or the pad. It has landed if both its feet are on the pad,
nothing of it touches the terrain, and it is moving no faster than twice
the Apollo lunar module's touchdown limits: 6.1 m/s downward and 2.44 m/s
sideways, doubled so that more visitors land. Anything else that touches has crashed. A lander that leaves the
display flies on out of sight, and has crashed only if it drops below the
display's bottom line, which goes on indefinitely to the left and right.

A landing does not end the flight. The landed lander stands still on the
pad, with a smiling face drawn over it, burning fuel if its throttles are
open, until thrust up greater than its weight lifts it off; then it flies
on, the face gone, and may land again or crash. After a crash the lander
stays down until Restart or until a pause has run, and then starts again
at the upper left with a full tank; a landed lander that stays on the pad
for its pad wait, 10 s, starts again the same way. Autoland flies each
flight that starts by itself, unless a hand flew any of the flight before
it.

The vehicles
============

``lander-a`` (X) and ``lander-b`` (Y) are two configurations, each in
both spellings, each with its own ports and state file so that the two can
run at once; ``tcs-conflict`` checks the pair. Each has:

* sensors that read its axis of the joystick, and its axis's position,
  velocity and acceleration;
* one actuator, its axis's thrust;
* ``to_value`` nodes for the readings;
* the joystick's reading passed through to the thrust, so that the pilot
  is in the loop and nothing aboard computes a control law (the
  ``to_value`` nodes still use floating point, as "Floating point" under
  `Limitations
  <https://vomlehn.github.io/tcspecial/docs/tcspecial.html#limitations>`__
  in the tcspecial manual says);
* a ``gateway_yamcs`` gateway, which takes the four values to the ground;
  lander-b's takes the ``landed`` and ``crashed`` signals too, each the
  text ``1`` or ``0``, typed ``string(1)`` so that Yamcs shows that text
  rather than its bytes, and the lander's ratings (see "The ratings, sent
  down").

``lander-a`` also sends the fuel left, and ``lander-b`` whether the lander
has landed or crashed. ``lander-a`` flashes the lander's white strobes too:
``strobes``, a rectangular wave of ``boolean``, lit for the first half of
every second from the start of each cycle, drives the simulated device
``lights`` from its ``moc-out``, which tcs-sim joins to the lander's
``lights`` input. So the strobes tcs-sim draws are the ones the vehicle lit.
Nothing about them is sent down, so the ground's windows flash nothing: they
draw the strobes steady and dim. Each logs to its own directory under
``/tmp/telemetry``.

They are ``examples/lander-a/`` and ``examples/lander-b/``. Their simulator
file is ``examples/lander-common/lander-sim.yaml``, which each directory
links as its own ``-sim.yaml``; in it each device says whose it is with
``configuration``, so that a tool reading the file with one configuration
takes that one's devices alone.

The link to the ground
======================

What passes between each vehicle and Yamcs is delayed by the time light
takes between the Moon and the Earth, about 1.28 seconds: 1.3 seconds, a
setting of the ground station. The delay is both ways: telemetry down, and
anything sent up, such as the connecting message and any command added
later, is held as long. Between each tcspecial's gateway and Yamcs the
ground station puts a relay that holds each datagram that long before
passing it on. A round trip is then about 2.6 seconds, so every timeout in
the connecting exchange between Yamcs and a vehicle has to be longer than
that.

What the ground shows is therefore 1.3 seconds behind tcs-sim's window;
the pilot's loop, from the joystick to the thrust, is aboard and is not
delayed.

The windows
===========

tcs-sim's window
----------------

For a world that has a two-dimensional body, tcs-sim's window shows, in a
pane at the left of its device panels:

* the landscape and the lander, drawn to scale, positive X to the right and
  positive Y upward, under a black sky with stars, which lander-a also
  sends down (see "The sky, sent down"), the lander
  white with thin black lines so that it shows against the sky and the
  ground, with the smiling face after a landing;
* "Landed", or on a crash "On the Moon, no one can hear you CRASH!", in
  words, and the fuel left, in words and as a
  bar; standing on the pad, under "Landed", "Starting again in N s", the
  whole seconds of the pad wait left, so that a visitor knows how long
  there is to read the rating or to lift off again; and after a crash,
  under its words, the same, the seconds of the pause left;
* below them, the X and Y position, velocity, "Landing speed",
  acceleration and thrust. "Landing speed" says how each axis's speed
  stands against its touchdown limit -- across either way against
  ``landing_drift``, down against ``landing_speed`` -- as "ok" within
  three quarters of it, "close" within it, and "too fast" past it, in
  bold, in Okabe-Ito's bluish green, and in a concern's yellow and an
  error's orange darkened to be read on white (tcs-ui's
  ``Colors.concern-text`` and ``Colors.error-text``); not red, which is
  kept for what is safety-critical, as a simulated lander is not. The
  velocity is shown in the same colour, always beside those words. The values are
  each named and with its unit, the thrust in kilonewtons, to the tenth:
  the throttle the lander burns at times the axis's full thrust, nought
  with the tank empty. From a crash until the lander starts again they stand at what
  it crashed with: the lander reports the velocity and acceleration it
  hit with while it is down, and the thrust stands as it was last seen
  flying. Those are the last values sent down, so the ground's window
  shows the same, a light time later;
* beside those, the joystick;
* below them, Pause, which halts the simulated world and resumes it, and
  Autoland, which tries to land the lander by flying it through the
  joystick, a landing not being certain.

Beside the pane, the device panels are in two boxes, one above the other:
"TCSpecial A", lander-a's devices, and under it "TCSpecial B",
lander-b's, each label inside its box at the top left, and each box's
panels three across in their names' order. Each panel's number is its
device's place in its own configuration, so each box's count from
nought.

Here is the pane flown by hand, low over the pad and coming down at
"close" to the limit, the joystick's lines showing where it is held:

.. figure:: shots/lander-flying.png
   :alt: tcs-sim's lander pane, the lander just over the pad, its Landing
         speed ok across and close down, and the joystick held part way up.

   Flying by hand, coming down close to the limit.

The same hand, cutting the engine once low, hits at 23 m/s, and the
readouts stand at what it hit with while the pause counts down:

.. figure:: shots/lander-crashed.png
   :alt: The pane a second after a crash, a fireball on the pad, the
         words "On the Moon, no one can hear you CRASH!" and "Starting
         again in 4 s", and Landing speed too fast down.

   Crashed, too fast, starting again in a few seconds.

And Autoland's landing, three seconds into the pad wait, with its rating:

.. figure:: shots/lander-landed.png
   :alt: The pane with the lander on the pad wearing a smiling face, the
         words "Landed" and "Starting again in 7 s", and "Efficiency 48%
         w/ Autoland" at the top right.

   Landed by Autoland, rated, starting again in 7 s.

The pictures here and the ground station's below are made by ``make
screenshots-lander`` from each window's own code, drawn in memory, with
the lander example's lander flown against its own physical model.

The pad has a flashing light on top of each of its end marks in
tcs-sim's window, the lander's own view. Those lights are the pad's, not
the vehicle's, so tcs-sim flashes them itself, by its window's clock; the
lander's white strobes are the vehicle's, flashed by lander-a (see "The
vehicles"). The ground's window draws the pad
without them, so that nothing flashing there draws the eye from what has
come down.

The ground's window
-------------------

The ground station's window reads the values from Yamcs several times a
second and shows:

* the landscape, from the run's simulator file, and the lander at the
  position sent down, smaller than tcs-sim's;
* the stars of tcs-sim's sky, as they are sent down: none at first, each
  appearing as its record arrives (see "The sky, sent down");
* the six values sent down, with "Landing speed" under the velocity, as
  tcs-sim's pane has it, and the thrust under the accelerations, worked
  out from the joystick's values as tcs-sim works it out from the
  throttles, and standing from a crash at what it was before it, as
  tcs-sim's does; and the fuel left;
* at the top right of the landscape, over the sky, the lander's latest
  landing ratings as they come down, the latest first, each as tcs-sim's
  and tcs-moc's panels say one: ``87.5%, Autoland, 10:03:12``, the rating,
  who flew it (``by hand`` where Autoland did not help) and the time of day
  it was rated (see "The ratings, sent down");
* a joystick like tcs-sim's, its two lines at the X and Y values the
  joystick sent down, or its plus when they are nought; the pointer does
  nothing there;
* "Landed", or "On the Moon, no one can hear you CRASH!", when the values
  sent down say so; and under either the seconds left before the lander
  starts again, its pad wait or its pause, counted from when the landed or
  crashed signal came down;
* a Restart button, which sends a command up through lander-b's gateway to
  a simulated device, ``restart``, joined to the lander's ``restart``
  input: each press a new count, the lander starting again at each, a light
  time after the press;
* under them, a box for each vehicle, "TCSpecial A" above "TCSpecial B" as
  in tcs-sim's window, each holding a panel for each node the ground hears
  from or commands through that vehicle's gateway, three across in their
  names' order: the node's name, and when its value last came down and what
  it was -- ``Last recv: 10:03:12: 450.00``, a decision in words such as
  ``not landed``, the latest rating as above, the stars come down so far --
  or for a device the ground commands, ``restart`` or ``sky_quench``, when
  it was last sent a number and what: ``Last sent: 10:03:15: 3``. Each time
  of day is in UTC, as every panel's is.

The Rust ground station, lander-station, shows the same flights as tcs-sim
does, a light time later, the joystick's lines at what was sent down, and
the same boxes of node panels under its Restart button (in the pictures,
each value's time is the pictures' ten in the morning):

.. figure:: shots/lander-station-flying.png
   :alt: lander-station's window, the lander just over the pad, Landing
         speed close down, the note "Everything here is 1.3 s behind the
         lander", both vehicles connected, and Restart.

   lander-station, the lander coming down close to the limit.

.. figure:: shots/lander-station-crashed.png
   :alt: lander-station's window after the crash, a fireball on the pad
         and "Starting again in 4 s".

   lander-station after the crash, counting down to the start again.

The lander always starts again by itself: after a crash once its pause
has run, and after a landing once its pad wait has, unless it lifts off
first. Nothing on the ground turns that off.

The sky, sent down
------------------

The ground's sky is tcs-sim's, sent down rather than worked out again:
the one place the stars are made is tcs-sim's ``physical::sky``, which its
pane draws and its lander sends. The lander's ``sky`` output is records, a
kind of terminal of its own, one for each star. lander-a's simulated
device ``sky`` sends them four to a packet, every 50 ms, round and round,
and the vehicle passes them down through its gateway, as bytes, to Yamcs's
``sky`` parameter. Each record is 16 bytes, most significant byte first:

* the sky's generation, how many stars it has, and the star's number, from
  nought, two bytes each;
* its radius, in tenths of a pixel of a scene 600 pixels wide, and its
  brightness, from nought to 255, a byte each;
* its place across and up, in centimetres, four bytes each.

No record is split between two packets, so a packet lost costs only the
stars it carried. The ground reads Yamcs for the latest packet several
times a second, so it misses some, besides those UDP loses on the way;
each comes round again on a later pass. The sky fills in over a few
seconds, and where packets are lost it is thinner for a while: less to
look at, and nothing else.

Once the ground has every star of a generation, it answers each further
packet of that generation with a quench: the generation, two bytes, sent
up through lander-a's second gateway, ``gateway_sky``, to the simulated
device ``sky_quench``, joined to the lander's ``sky_quench`` input.
While that input holds the sky's generation, nothing is sent. A quench
lost on the way is answered again by the next packet, so the sending
stops a round trip after the sky is whole. The quench has a gateway of
its own because a gateway passes what the ground sends to every device
it feeds, and lander-a's first gateway once fed ``autorestart``, which
would have read a quench as an order. A sky made again would have a new generation, sent
afresh and gathered afresh; tcs-sim makes its sky once a run, as
generation 1.

The ratings, sent down
----------------------

tcs-sim's window rates each landing (see the requirement for its rating
in docs/tcs-sim-design.rst) and gives the rating to the lander as it
shows it: it drives the lander's ``rating`` input to the rating,
``rating_autoland`` to whether Autoland helped, and then ``rated`` to a
new count, which takes the two, stamped with the time of day, into the
lander's latest 20 ratings. The lander's ``ratings`` output sends them
as records of 16 bytes, the latest first, four to a packet every fifth
of a second, round and round as the sky goes: when it was rated, in
milliseconds since the Unix epoch, eight bytes; the rating, in tenths of
a percent, two bytes; one where Autoland helped and nought where not, a
byte; and five bytes of nought. The simulated device ``ratings`` sends
them to lander-b, whose gateway passes them down, as bytes, to Yamcs's
``ratings`` parameter, and the ground's window lists them. A packet
missed is had on a later pass, and the ground keeps each rating by when
it was rated, so a rating comes once however often it arrives.

Xmas Lander
===========

Xmas Lander is this example for the season, with nothing changed but its
simulator file, ``examples/xmas-lander/xmas-lander-sim.yaml``: the same
two configurations, the same ground stations, the same flight. The file
states ``appearance: sleigh``, and the windows that draw with tcs-sim's
pictures -- tcs-sim's own and ``lander-station``'s -- draw a sleigh with
Santa Claus in it, his sack of presents emptying as the fuel burns,
sparkles where the lander's plumes would be, a lantern for its strobes,
and wrapped presents for a crash's debris. Its outline is the sleigh's
silhouette, 43.5 m long and 40.5 m high, onto which tcs-sim fits its
picture, and which is what meets the ground. Its pad is twice the
lander's, 180 m, and a brick chimney 60 m high and as wide stands on it,
``chimney: "60 m"``: the chimney's top is the pad, its two lights on the
top's corners, and its walls are ground, which a sleigh flown into them
crashes against. It is dressed for Christmas: a garland hung in swags
along its crown, a gold bauble on each hook, and stockings hung below
the crown, each with a white cuff. Its landing limits are half as wide again as the
lander's, 9.15 m/s down and 3.66 m/s across. Its words are its own: "Ho
ho ho! Landed" on the pad, and "On Christmas Eve, everyone can hear you
CRASH!" for a crash.

Each ground station takes the simulator file to start from as an option,
``--simulator``, the lander's where it is not given, and makes the run's
landscape from it with a pad as wide as that file's; the chimney the
file states stands on it. The Python station's
window draws the outline, so it shows the sleigh's silhouette in white,
and the chimney as ground, its top marked as the lander's pad is; it
says the sleigh's words.
Making the pictures a setting of the simulator file, rather than an example
of their own, keeps one copy of the configurations, the stations and the
flight, so that the two examples cannot drift apart.

The sleigh flown by hand, eased off further than the lander's flight above
for its wider limits, coming down close to them, a few sparkles under its
runners:

.. figure:: shots/xmas-lander-flying.png
   :alt: tcs-sim's lander pane, a green sleigh with Santa Claus in it over
         the wide pad, the top of a brick chimney standing where the pad
         was, its Landing speed ok across and close down, and the joystick
         held part way up.

   Xmas Lander flying by hand, coming down close to the limit.

And crashed, four seconds on, the fireball faded and the presents strewn
over the pad:

.. figure:: shots/xmas-lander-crashed.png
   :alt: The pane four seconds after a crash, wrapped presents on the pad
         under a faint fireball, the words "On Christmas Eve, everyone can
         hear you CRASH!" and "Starting again in 1 s".

   Xmas Lander crashed, its presents strewn.

Now and then a reindeer gallops across the sky behind the sleigh: one in
each thirty seconds of the window's clock, twelve seconds crossing, at a
height drawn at random above the highest ground; one in each run of seven
has a red nose, marked by a glow about it as well as by its colour. Each
window flies its own, on its own clock, so tcs-sim's and the ground
station's do not fly together; the vehicles know nothing of them. Here
the first red-nosed one, a third of the way across, over the sleigh
flying as above:

The sleigh's stars twinkle, and about one in five is red and one in five
green, the rest white. Each star's colour and twinkle are drawn from its
place, so tcs-sim's pane and the Rust ground station, which draws the
stars as they come down, give every star the same ones. The sky is
painted at the start into ten pictures, each star at a different point
in its twinkle in each, dimming to three tenths of its brightness at the
darkest, once or twice a round; the window steps through them, one each
0.15 s, so that a frame costs what the lander's one still sky does. A red
or green star is drawn as a small disk, as bright as the brightest stars:
as a single pixel, as most of the stars are, it would be too dark on the
black sky to be told from a faint white one. The colours are decoration,
telling nobody anything, and the Python station's window draws its stars
white and still.

Xmas Lander has sound, in tcs-sim's pane and the web page, though not
in the ground stations: a shake of sleigh bells at each stride of a
reindeer's gallop, as its hooves land at the bottom of its bob, panned to
where it flies and louder in the middle of its crossing than at its
ends; Santa's "Ho ho ho!" when the sleigh lands on the chimney's top;
and a thump when it crashes. Each sound is made from arithmetic when the
pane opens, at the output's own rate, and nothing recorded is played:

* The bells are a PhISEM model, after Perry Cook, "Physically Informed
  Sonic Modeling (PhISEM): Synthesis of Percussive Sounds", Computer
  Music Journal 21:3 (1997). A shake swings the harness forward and back,
  0.13 s apart, each swing putting energy into the bells, which dies
  away; while it lasts, the bells' pellets strike them at random, more
  often the more energy is left. Each strike is a click that sets one of
  six small bells ringing, from 2.1 to 3.5 kHz, a little out of tune with
  each other, each in four inharmonic partials, its fundamental ringing
  for about a quarter of a second. There are four shakes, each from its
  own seed, so that the gallop does not repeat one.
* "Ho ho ho!" is a formant synthesizer after Dennis Klatt, "Software for
  a cascade/parallel formant synthesizer", JASA 67:3 (1980): Rosenberg
  glottal pulses (JASA 49:2, 1971), closing sharply, and deep, falling
  from about 95 Hz to 66 Hz in the last "ho", and breath noise for each
  "h", through resonators in cascade set to the formants of an "o" near
  the vowel men give "boat", as Hillenbrand and others measured it (JASA
  97:5, 1995), but rounder. Each "o" is short and glides into a long
  "oo", held to the end with the mouth nearly closed, as English says
  "oh". The output is brightened, as speech synthesizers' commonly is, so
  that the voice is not muffled.
* The thump is a sine falling from about 110 Hz to 42 Hz and dying away,
  with a short burst of low noise at its start.

Sound is on when the pane opens, and its Sound button turns it off and
on. tcs-sim plays it through the desktop's default sound output, by cpal,
which on Linux is ALSA's; where there is none, tcs-sim says so once on
its standard error and goes on silent. The web page plays it through the
browser's Web Audio, which a browser starts only once the page is
pressed, touched or typed at, so a sound cued before then is not played.
``make sounds-xmas`` writes each sound, and a reindeer's whole crossing
as the pane cues it, as WAV files in ``target/xmas-sounds``, to be
listened to without running anything.

.. figure:: shots/xmas-lander-reindeer.png
   :alt: tcs-sim's lander pane, a light brown reindeer with antlers and a
         glowing red nose galloping rightward high in the sky, over the
         sleigh coming down toward the wide pad.

   A red-nosed reindeer over Xmas Lander.

And landed by Autoland, the sleigh on the chimney's top, Santa smiling,
his sack smaller for the fuel burned on the way down:

.. figure:: shots/xmas-lander-landed.png
   :alt: tcs-sim's lander pane, the sleigh standing on the chimney's top
         with a smiling face over Santa, a green garland along the
         chimney's crown and four stockings hung below it, the words "Ho
         ho ho! Landed" and "Starting again in 7 s", and "Efficiency 45%
         w/ Autoland".

   Xmas Lander landed on the chimney.

How it was made
===============

In this order, each stage checked before the next:

1. **One world for two tcspecials.** tcs-sim takes more than one
   configuration, and one simulator file whose devices say which
   configuration each belongs to, with one world and one window for both.
2. **Physical.** In ``tcsprotocol`` for the format and in tcs-sim for the
   simulation, as ``body`` and ``engine`` are:

   * ``lander``, the craft and the ground it lands on in one component,
     since a component sees only what is held at its inputs and the ground
     has to see the lander move, and the tank has to be filled again when
     it starts again: dry mass, fuel, specific impulse, full thrust on each
     axis, the Moon's gravity, its start, the display's size, the ground,
     the pad, its outline, the touchdown limits and the pause, read and held
     to the landscape's rules; the throttle on each axis, from -1 to 1, as
     inputs; the X and Y position and velocity, the fuel left, and landed
     and crashed, as outputs. The thrust, mass and fuel are as described
     above, extending what ``body`` and ``engine`` do on one axis.
   * ``joystick_3_4``, the three-armed joystick: two inputs, which tcs-sim's
     window drives as a simulated
     actuator drives an input, and two outputs, X and Y from -1 to 1, which
     simulated sensors report.
   * a unit, metres per second squared, for the acceleration: a type in
     ``tcsprotocol/xtce/types.xtce`` and the unit table. It changes the
     interface digest every configuration states, so it comes last, and
     with it the lander's two accelerations as outputs.

3. **tcs-sim's window**, as described above.
4. **The vehicles**, ``lander-a`` and ``lander-b``, as described above.
5. **The ground station**, ``examples/lander/lander_yamcs.py``: it makes the
   landscape from the seed and writes it into the run's simulator file;
   starts Yamcs with an instance for each vehicle, a delaying relay on
   each of their links, tcs-sim with both configurations, and both
   tcspecials; and opens its window.
6. **The rest of an example**:

   * each vehicle's diagram, ``lander-a.svg`` and ``lander-b.svg``, naming
     every node, and its XTCE, ``lander-a.xtce`` and ``lander-b.xtce``,
     from ``make xtce``;
   * tests: the landscape's rules kept for many seeds; thrust against mass,
     the fuel running out, landing and crashing at the limits and leaving the
     display; the joystick's mapping; the delay; the pair of vehicles, with
     ``tcs-conflict``;
   * ``make run-lander``, and ``lander`` in tcsx's lists of examples run
     by their own ground station and through Yamcs;
   * a section in ``examples/README.md``, "The lander example" in the
     tcspecial manual with its figure, the pair in ``make check``'s
     comparison of spellings, and the new components and unit in the tcs-sim
     manual;
   * the packaging, so that tcspecial-examples carries every new kind of
     file, and so that the container has the example.

7. **Commanding it, and its sky.** Once it was flying:

   * Restart, a simulated device ``restart`` on ``lander-b`` joined to
     the lander's ``restart`` input, and Disable and Enable Autorestart,
     ``autorestart`` on ``lander-a``, joined to its ``autorestart`` input,
     each commanded from the MOC's window through its vehicle's gateway;
   * the sky, made once in tcs-sim's ``physical::sky``, drawn by its pane
     and sent down as the lander's ``sky`` records through ``lander-a``,
     and quenched through ``lander-a``'s ``gateway_sky``, as in "The sky,
     sent down";
   * the joystick a T, with no arm below its middle, since nothing pushes
     the lander down, and the bottom engine, once lit, at no less than a
     tenth of its full thrust;
   * a lander that leaves the display flying on, crashing only below the
     display's bottom line.

8. **Flying on after a landing.** A landed lander stands on the pad until
   thrust greater than its weight lifts it off. With autorestart, then
   switched by the ground, it starts again after its pad wait, 10 s, longer than a crash's pause, so
   that whoever is at the joystick has time to lift off and land again,
   Autoland staying off; a lift-off ends the wait, and the next landing
   begins a new one. Every flight autorestart starts is flown by
   Autoland, so that a booth nobody is at keeps flying.
9. **Always starting again.** Disable and Enable Autorestart went, from
   both ground stations, with the ``autorestart`` device and gateway on
   ``lander-a`` and the lander's ``autorestart`` input: the lander now
   always starts again by itself, after its pause or its pad wait.
