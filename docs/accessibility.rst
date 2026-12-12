=============
Accessibility
=============

.. contents:: Table of Contents
   :depth: 2
   :local:

What we mean by it
==================

The TCS windows -- tcs-moc, tcs-sim, tcs-cfge and tcs-verify's start-up
window -- are meant to be usable by people who do not see colour, or the
screen, as most people do. In particular:

1. **Colour never carries a meaning alone.** Everything a colour says is
   also said by a word, a shape, a line style or a pattern, so that a
   colour-blind reader, or one using a monochrome display, misses nothing.
2. **The colours are ones a colour-blind reader can tell apart.** They are
   from the palette Okabe and Ito designed for that, which readers with
   each common kind of colour blindness can distinguish.
3. **Red means danger, and nothing less.** Red is kept for what is
   safety-critical, as IEC 60073 and EN 60204-1 keep it on machinery and
   ISO 3864 on safety signs, so that red is never seen for less.
4. **Text can be read.** Words in a colour are darkened until they have
   at least the contrast WCAG 2.2 asks of text on the window's white
   (4.5 to 1), text can be made larger (see `Text size`_), and the windows
   can be drawn dark, or in high contrast (see `Themes`_).
5. **tcs-sim's controls can be worked without a mouse and heard by a
   screen reader.** See `The keyboard`_ and `Screen readers`_.

The standard these follow, where one applies, is the Web Content
Accessibility Guidelines, WCAG 2.2, which Section 508 in the United States
and EN 301 549 in Europe also point to for software. Each section below
names the WCAG success criteria it serves.

Colour
======

WCAG 2.2: 1.4.1 (use of colour), 1.4.3 (contrast), 1.4.11 (non-text
contrast).

The colours, and what each means
--------------------------------

.. list-table:: Table 1. The colours the TCS windows use for a meaning.
   :header-rows: 1
   :widths: 14 12 37 37

   * - Colour
     - Value
     - Means
     - Also said by
   * - Red, drawn as vermillion
     - #D55E00
     - Something safety-critical: a vehicle reporting that something
       aboard is wrong.
     - The beacon light's words; an indicator light's label.
   * - Orange
     - #E69F00
     - An error: something that must be put right, such as a
       configuration refused.
     - The words naming the error, in #A65300, which reads on white at
       5.4 to 1; an outline round a shape.
   * - Yellow
     - #F0E442
     - A concern: something that might be wrong, and might be meant, such
       as a terminal nothing is linked to, or a bar graph's value past its
       scale.
     - The words naming the concern, in #706000 (6.3 to 1); an outline
       round a shape; a bar graph's black stripes and the arrow at the end
       its value passed.
   * - Blue, bluish green, sky blue, reddish purple
     - #0072B2, #009E73, #56B4E9, #CC79A7
     - Nothing beyond telling one thing from another: the lines of a plot,
       a bar graph's fill, a light's colour.
     - A legend naming each beside its colour; a label on the thing
       itself.

Where they are used
-------------------

* **tcs-moc's plots** name each line in the legend beside its colour, with
  its latest reading; the band behind a reading says in words which region
  it is in; a switch's state is in words beside its strip and on it.
* **tcs-cfge** marks a refused node in orange with an outline and says why
  in words, and a concern in yellow the same way.
* **tcs-sim's Controls and displays pane**:

  * a toggle switch's position is read from its lever and the ON or OFF
    engraving left showing;
  * a selector switch's from its pointer, and the position's name set in
    bold;
  * an indicator light's from whether its lens is filled -- lit, it is
    filled in its colour with a glow; unlit, its lens is white -- and from
    its label, set in bold when it is lit. White is not among the colours a
    light may be lit in, since it would look unlit;
  * a bar graph out of its range from yellow and black stripes across the
    whole bar, as ISO 3864 marks a hazard, and an arrow beyond the end it
    passed, pointing the way the value went.

The keyboard
============

WCAG 2.2: 2.1.1 (keyboard), 2.4.3 (focus order), 2.4.7 (focus visible).

Every control in tcs-sim's Controls and displays pane can be worked from
the keyboard:

1. Press **Tab** to go to the next control, and **Shift+Tab** to go back,
   in the order the pane shows them, top to bottom. A click on a control
   also gives it the keyboard.
2. A blue ring, 2 pixels thick, shows which control the keys will work.
3. Work it with the keys in Table 2.

.. list-table:: Table 2. The keys that work each of tcs-sim's controls.
   :header-rows: 1
   :widths: 20 35 45

   * - Control
     - Keys
     - What they do
   * - Toggle switch
     - Space or Enter
     - Throws it over.
   * - Selector switch
     - Down arrow, Up arrow
     - Turns it one position clockwise, or back, stopping at either end.
   * - Slider
     - Right or Up arrow, Left or Down arrow
     - One step more, or one less, stopping at either end.

A constant, an indicator light and a bar graph are not worked, and Tab
passes them by.

Screen readers
==============

WCAG 2.2: 1.1.1 (non-text content), 4.1.2 (name, role, value).

tcs-sim's windows are drawn with Slint, which tells the desktop's screen
reader about them through AccessKit: on Linux through AT-SPI, which Orca
reads. Each of the Controls and displays pane's controls and displays says
what it is (its role), what it is called (its name, as the simulator file
gives it) and where it stands (its value), as Table 3 shows.

.. list-table:: Table 3. What a screen reader is told of each of
   tcs-sim's controls and displays.
   :header-rows: 1
   :widths: 18 18 44 20

   * - Type
     - Role
     - Value
     - Actions
   * - Toggle switch
     - switch
     - checked when it is on
     - press, which throws it
   * - Selector switch
     - slider
     - the chosen position's name
     - increase, decrease
   * - Slider
     - slider
     - its value, with its least, its most and its step
     - increase, decrease
   * - Constant
     - text
     - its value
     - none
   * - Indicator light
     - text
     - its label: the on label lit, the off label unlit
     - none
   * - Bar graph
     - progress indicator
     - its value, and "above its range" or "below its range" past either
       end
     - none

The lander's picture, in tcs-sim's lander pane and in tcs-moc, is told to
a screen reader in its words only. Its sky and ground, the lights on the
lander and on the landing pad, and the engines' plumes are decoration:
they tell a person nothing the words do not, and a screen reader is not
told of them.

tcs-moc's and tcs-cfge's windows, and tcspecial's visual window, are drawn
with Slint too, and their text is read as it stands. What is drawn rather
than written is told as Table 4 shows.

.. list-table:: Table 4. What a screen reader is told of what tcs-moc and
   tcs-cfge draw.
   :header-rows: 1
   :widths: 22 14 44 20

   * - What
     - Role
     - Name, and what follows it
     - Actions
   * - A node of the diagram, in tcs-cfge and tcspecial's visual window
     - list item
     - its name; then its type, that something is wrong with it where
       something is (its window says what), and what a subdiagram holds;
       and whether it is selected
     - press, which opens its window
   * - A line of the diagram
     - text
     - its tip: both ends, the input it arrives at and its comment
     - none
   * - The beacon light, in tcs-moc and the beacon example
     - image
     - "beacon light"; the stage written beside it, read next, says
       what its colour means
     - none
   * - A panel of tcs-moc's plot
     - image
     - "plot of" its unit, and the span shown; each trace's latest
       reading is in the legend above it, read as text
     - none
   * - A switch's strip under the plot
     - image
     - what the switch drives, "on and off over time", and the span; the
       state beside it says whether it is on now
     - none

A node's name and type, drawn on it, and a line's label and comment,
drawn beside it, are not read a second time.

Text size
=========

WCAG 2.2: 1.4.4 (resize text).

Every TCS window is set in one type size, no text in it smaller, and
tcs-sim's Controls and displays pane is set in it too, its scales'
labels and its engravings among the rest, so the whole window grows
together. Slint follows the desktop's own scaling, which is the usual way to
make every program's text larger. To make only the TCS windows larger:

1. Choose a factor: ``1.5`` makes everything half as large again, ``2``
   twice as large.
2. Start the program with ``SLINT_SCALE_FACTOR`` set to it::

      SLINT_SCALE_FACTOR=1.5 tcs-sim examples/thermostat/thermostat.ytcs

   tcs-moc passes its environment on to the tcs-sim it starts, so
   setting it for tcs-moc scales tcs-sim's window too.
3. Check: the window opens larger, and its text, its controls and the
   lines round them have all grown in step. If the window is then larger
   than the screen, choose a smaller factor.

Themes
======

WCAG 2.2: 1.4.3 (contrast), 1.4.6 (enhanced contrast), 1.4.11 (non-text
contrast).

The windows can be drawn in three themes:

.. list-table:: Table 5. The themes.
   :header-rows: 1
   :widths: 20 80

   * - Theme
     - What it is
   * - ``light``
     - Dark words on white: the default.
   * - ``dark``
     - Light words on a near-black, for a dark room.
   * - ``high_contrast``
     - Black words on white, every kind of text at least 7 to 1 from the
       window, as WCAG's AAA level asks, and every edge the programs draw
       black, text fields' among them. Slint draws the edges of buttons and
       of drop-down lists, which stay faint.

Which one is a person's own choice, not the configuration's: two people
reading one configuration may each read it in their own theme. It is chosen
in one file for every TCS window:

1. Make the directory, if it is not there::

      mkdir -p ~/.tcs/tcs-ui

   ``~/.tcs`` holds every TCS program's settings, each in a directory of
   its own; the theme is in tcs-ui's, the library that draws every window.
2. Put the theme in ``settings.yaml`` there, on a line of its own::

      theme: dark

3. Start the program again: tcs-moc, tcs-sim or tcs-cfge. The theme is read
   as each starts, and tcs-moc's tcs-sim reads the same file.
4. Check: the window opens in the theme. Slint's own buttons and fields
   follow it too.

The file is read as carefully as a configuration is. A word that is not a
setting, or a theme that is not one of the three -- ``theme: drak`` -- stops
the program before a window opens, with a message naming the file and the
line; take the line out, or put it right. A file that is not there, or that
says nothing, is the light theme.

What a theme does not change:

* The beacon's light, whose colours say how the vehicle is, and are the
  same in every theme, red among them.
* An error's orange fill and a concern's yellow fill; their words are
  darkened or lightened to be read on the window.
* The colours of a plot's lines and of the kinds of node, which tell them
  apart -- but in the dark theme a plot's black line is drawn white and its
  first line sky blue (its blue moves to the fourth line), and the
  configuration's drawing in tcs-cfge is shown in a dark palette of its
  own, the same families turned over: dark panes, lighter lines and light
  nodes written on in black (see `the tcs-cfge design
  <tcs-cfge-design.html#the-dark-palette>`__).
* tcs-sim's hardware faces -- switch plates, knobs, lamp lenses, a bar
  graph's face -- and the lander's scene, which look as the things they
  stand for do, whatever the room's light. The words on a plate, such as a
  toggle switch's ``ON`` and ``OFF``, are black in high contrast, the plate
  being the same.
* The Python windows of the examples, drawn with Tk (``tcs_ui`` in
  Python), which are light: they read no settings.
* tcspecial's visual window, which is light: tcspecial is flight software,
  and reads nothing of a person's own.

The colours of every theme are stated once, in ``tcs-ui/ui/colors.slint``,
as one scale of steps from the window to the strongest words, which a dark
theme turns over, as Radix Colors' and Material Design's tonal scales do.
A text field's hint -- what to type, shown while it is empty -- is drawn in
that scale too (``tcs-ui/ui/field.slint``), since Slint's own placeholder
grey, about 5.7 to 1 on white, is short of high contrast's 7 to 1. In high
contrast the same file draws a text field's edge black, and twice as wide
while the field has the keyboard, since Slint's own edge is about 1.1 to 1.

Problems with any of this are bugs: open an issue at
https://github.com/vomlehn/tcspecial/issues and say what you use -- the
screen reader, the desktop, the scale factor -- and what went wrong.
